import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { EventEmitter } from 'node:events';
import { Writable } from 'node:stream';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

import { createTerminalInputParser, parseKeyInput, parsePickerInput, parseTerminalInput } from '../src/input.mjs';
import { applyPosePickerEvent, buildPosePickerItems, createPosePickerState, filterPosePickerItems, formatPosePickerLines, hitTestPosePicker, openPosePicker } from '../src/pose-picker.mjs';
import { discoverSkins, extractWebmFrames, resolveActionFrames, resolveActiveSkinId } from '../src/frames.mjs';
import { KO_ACTION_COPY, actionLabel, getSleepVariant, getIdleTimeSlot, normalizeLanguage, quotaPoolLabel, t as translate, wrapPetPokes } from '../src/i18n-ko.mjs';
import { getPaths, writeJsonAtomic } from '../src/paths.mjs';
import { formatPlayerDialogue, hasBatchim, sanitizePlayerName } from '../src/player-name.mjs';
import { decodePng } from '../src/png.mjs';
import { createQuotaPoller } from '../src/quota-poller.mjs';
import { createHalfblockRenderer, renderHalfblock } from '../src/render-halfblock.mjs';
import { createKittyRenderer, DEFAULT_MAX_IMAGES } from '../src/render-kitty.mjs';
import { createCompanionEngine, createFastPoseScheduler, createTokenReward, filterIdleAmbientActions, getPoseLayout, isTelemetryCancellingHookWork } from '../src/state.mjs';
import { displayWidth, splitGraphemes, wrapText } from '../src/text.mjs';
import { computeHeaderHitRegions, computeLayout, createBubbleDebugLogger, createInputDebugLogger, createMouseGestureController, createWheelGate, formatBubbleBox, formatHeader, formatHelpLines, formatMetrics, formatScaleBadge, MOUSE_DISABLE_SEQ, MOUSE_ENABLE_SEQ, TERMINAL_RESTORE_SEQ, preloadPoseLookahead, resolveMouseAction, resolveMouseZone, stateBorderColor, xterm256ToRgb } from '../src/tui.mjs';
import { computeSpritePlacement, normalizeScale, SCALE_MODES } from '../src/sprite-geometry.mjs';
import { normalizeSelection, extractSelectedText, highlightRowLine, buildOsc52Sequence, copyToClipboard } from '../src/selection.mjs';

const PLUGIN_DIR = getPaths().pluginDir;
const STATUSLINE_BRIDGE = fileURLToPath(new URL('../bin/statusline-bridge.mjs', import.meta.url));

/** Create deterministic five-second animation assets and isolated runtime files. */
function loopFixture() {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-loop-'));
  const paths = { ...getPaths(), pluginDir: PLUGIN_DIR, runtimeDir: dir, hookStatePath: join(dir, 'state.json'), quotaSnapshotPath: join(dir, 'quota-snapshot.json'), telemetryPath: join(dir, 'telemetry.json'), tuiConfigPath: join(dir, 'config.json'), customQuotesPath: join(dir, 'quotes.json'), frameCacheDir: join(dir, 'frames') };
  for (const id of ['idle', 'coding', 'reading', 'searching', 'wrench', 'error', 'done', 'petting', 'pout_turn', 'dangling', 'sweat', 'eat_tokens', 'running', 'spin', 'magic', 'proud']) {
    const folder = join(paths.frameCacheDir, id);
    mkdirSync(folder, { recursive: true });
    const frames = Array.from({ length: 50 }, (_, i) => `${i}.png`);
    writeJsonAtomic(join(folder, '.manifest.json'), { version: 1, fps: 10, frames });
    for (const frame of frames) writeFileSync(join(folder, frame), 'frame');
  }
  /** @param {Partial<import('../src/types.d.ts').HookSessionState>} state */
  const hook = state => writeJsonAtomic(paths.hookStatePath, { latestConversationId: 'conv', sessions: { conv: { conversationId: 'conv', bubbleEvents: [], ...state } } });
  return { paths, hook, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

test('traditional Chinese locale aliases and built-in plus custom dialogue', async () => {
  for (const tag of ['zh-TW','zh_Hant','zh-Hant-HK','zh-HK','zh-MO']) assert.equal(normalizeLanguage(tag),'zh-TW');
  for (const tag of ['zh','zh-CN','zh-SG']) assert.equal(normalizeLanguage(tag),'zh');
  assert.equal(translate('zh-TW','overlay.ringDisplay.click'),'點擊顯示');
  assert.equal(translate('zh-TW','overlay.skin'),'服裝');
  for (const key of ['tui.help.skin','tui.picker.title','tui.hint.narrow']) assert.notEqual(translate('zh-TW',key),key);
  const f = loopFixture();
  try {
    const book = JSON.parse(readFileSync(join(PLUGIN_DIR,'sidecars','gemini_chan','quotes-zh-TW.json'),'utf8'));
    const engine = await createCompanionEngine({paths:f.paths,language:'zh-TW',enableQuotaPolling:false});
    const now = Date.now(); engine.tick(now);
    engine.handleAction('feed',now+1);
    assert.ok(book.states.eat_tokens.includes(engine.tick(now+2).bubble?.text));
    writeJsonAtomic(f.paths.customQuotesPath,{languages:{'zh-TW':{states:{eat_tokens:['繁體自訂點心']}}}});
    const custom = await createCompanionEngine({paths:f.paths,language:'zh-TW',enableQuotaPolling:false,random:()=>0});
    const samples = new Set();
    for (let i=0;i<30;i++) { const at=now+i*10000; custom.tick(at); custom.handleAction('feed',at+1); samples.add(custom.tick(at+2).bubble?.text); }
    assert.ok(samples.has('繁體自訂點心'));
    assert.ok(book.states.eat_tokens.some((/** @type {string} */ value)=>samples.has(value)));
    engine.dispose?.(); custom.dispose?.();
  } finally { f.cleanup(); }
});

test('skin extraction isolates custom nonstandard videos and resolves frames with fallback', () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-skins-'));
  try {
    const pluginDir = join(dir, 'plugin');
    const skinPacksDir = join(dir, 'runtime', 'packs', 'skins');
    const packDir = join(skinPacksDir, 'custom');
    mkdirSync(packDir, { recursive: true });
    mkdirSync(join(pluginDir, 'sidecars', 'gemini_chan'), { recursive: true });
    mkdirSync(join(pluginDir, 'assets', 'states'), { recursive: true });
    writeFileSync(join(pluginDir, 'assets', 'states', 'idle_01.png'), readFileSync(join(PLUGIN_DIR, 'assets', 'states', 'idle_01.png')));
    writeJsonAtomic(join(pluginDir, 'sidecars', 'gemini_chan', 'actions.json'), [{ id: 'idle', frames: [] }]);
    execFileSync('ffmpeg', ['-v','error','-f','lavfi','-i','color=c=red:s=80x80:r=2:d=1','-c:v','libvpx-vp9',join(packDir,'clip.webm')]);
    writeFileSync(join(packDir, 'still.png'), readFileSync(join(PLUGIN_DIR, 'assets', 'states', 'idle_01.png')));
    writeJsonAtomic(join(packDir, 'pack.json'), { name:'Custom', priority:20, autoTrigger:{routineSlots:['late_night']}, actions:{ idle:{video:'clip.webm',frames:['still.png']}, coding:{video:'clip.webm'} } });
    const packs = discoverSkins({pluginDir, skinPacksDir});
    const pack = packs.get('custom');
    assert.ok(pack);
    assert.equal(resolveActiveSkinId('auto', {slot:'late_night',localDateKey:'2026-12-09',isNoonWindow:false,greetingScene:null,greetingDateKey:null}, packs), 'custom');
    const action = {id:'idle'};
    assert.equal(resolveActionFrames(action, {pluginDir,frameCacheDir:join(dir,'cache')}, {skinPack:pack}).paths[0],join(packDir,'still.png'));
    assert.equal(resolveActionFrames({id:'coding',frames:['idle_01.png']}, {pluginDir,frameCacheDir:join(dir,'cache')}, {skinPack:pack}).paths[0],join(pluginDir,'assets','states','idle_01.png'));
    const first = extractWebmFrames({pluginDir,skinPacksDir,cacheDir:join(dir,'cache'),fps:2,width:80,height:50});
    assert.equal(first.find(result=>result.id === 'custom/idle')?.status,'extracted');
    const cached = resolveActionFrames(action, {pluginDir,frameCacheDir:join(dir,'cache')}, {skinPack:pack});
    assert.equal(cached.source,'webm-cache');
    assert.match(cached.paths[0], /_skins\/custom\/idle\//);
    const decoded = decodePng(readFileSync(cached.paths[0]));
    assert.equal(decoded.width,80);
    assert.equal(decoded.height,50);
    assert.equal(decoded.data[3],0, 'letterbox padding remains transparent');
    assert.equal(extractWebmFrames({pluginDir,skinPacksDir,cacheDir:join(dir,'cache'),fps:2,width:80,height:50}).find(result=>result.id === 'custom/idle')?.status,'cached');
    assert.equal(resolveActionFrames({id:'missing'}, {pluginDir,frameCacheDir:join(dir,'cache')}, {skinPack:pack}).source,'static-png');
  } finally { rmSync(dir, {recursive:true,force:true}); }
});

test('skin keys, CLI validation and narrow help are available', () => {
  assert.deepEqual(parseKeyInput('oOrR'), ['cycle_skin','cycle_skin']);
  const run = (/** @type {string[]} */ args) => spawnSync(process.execPath, ['bin/gemini-chan-tui.mjs', ...args], {encoding:'utf8'});
  assert.equal(run(['--skin','../bad']).status,2);
  assert.equal(run(['--skin','missing-pack']).status,2);
  for (const lang of /** @type {const} */ (['ko','en','ja','zh'])) {
    const lines = formatHelpLines(40,16,key=>translate(lang,key));
    assert.ok(lines.some(line=>line.includes('o / O')));
    assert.ok(lines.every(line=>displayWidth(line)<=40));
  }
});

test('skin auto boundaries, manual selection, persistence and special-loop deferral', async () => {
  const f = loopFixture();
  try {
    const folder = join(f.paths.frameCacheDir, '_skins', 'pajamas', 'idle');
    mkdirSync(folder,{recursive:true});
    writeJsonAtomic(join(folder,'.manifest.json'),{version:1,fps:10,frames:['0.png','1.png']});
    writeFileSync(join(folder,'0.png'),'skin0'); writeFileSync(join(folder,'1.png'),'skin1');
    const engine = await createCompanionEngine({paths:f.paths,enableQuotaPolling:false,claimGreeting:()=>false});
    const day = new Date(2026,5,2,14,0).getTime();
    const night = new Date(2026,5,2,23,0).getTime();
    let snap = engine.tick(day);
    assert.equal(snap.activeSkinId,'default');
    assert.ok(snap.availableSkins.some(s=>s.id==='pajamas'));
    snap = engine.tick(night);
    assert.equal(snap.activeSkinId,'pajamas');
    assert.match(snap.framePath ?? '', /_skins\/pajamas\/idle\//);
    engine.setSkin('default',night+1);
    snap = engine.tick(night+1); assert.equal(snap.activeSkinId,'default');
    engine.setSkin('pajamas',night+2);
    snap = engine.tick(night+2); assert.equal(snap.activeSkinId,'pajamas');
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath,'utf8')).skin,'pajamas');
    engine.setSkin('auto',day);
    const boundary = new Date(2026,5,2,21,59,59).getTime();
    engine.tick(boundary);
    engine.handleAction('feed',boundary+1);
    snap = engine.tick(boundary+1); assert.equal(snap.pose,'eat_tokens');
    snap = engine.tick(boundary+1100); assert.equal(snap.activeSkinId,'default');
    snap = engine.tick(boundary+6000); assert.equal(snap.activeSkinId,'pajamas');
    engine.setSkin('default',boundary+6001);
    assert.equal(engine.tick(boundary+6001).activeSkinId,'default');
    engine.dispose?.();
    const restored = await createCompanionEngine({paths:f.paths,skin:'pajamas',enableQuotaPolling:false,claimGreeting:()=>false});
    assert.equal(restored.tick(day).activeSkinId,'pajamas');
    restored.handleAction('toggle_bubbles',day);
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath,'utf8')).skin,'default');
    restored.handleAction('cycle_skin',day);
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath,'utf8')).skin,'auto');
    restored.dispose?.();
  } finally { f.cleanup(); }
});

test('switching skins invalidates pending frames and keeps the narrow header bounded', async () => {
  const f = loopFixture();
  try {
    const skinPacksDir = join(f.paths.runtimeDir,'packs','skins');
    for (const [id,priority] of [['first',10],['second',20]]) {
      const dir = join(skinPacksDir,String(id));
      mkdirSync(dir,{recursive:true});
      writeFileSync(join(dir,'reading.png'),'frame');
      writeJsonAtomic(join(dir,'pack.json'),{name:id,priority,autoTrigger:{routineSlots:['late_night']},actions:{reading:{frames:['reading.png']}}});
    }
    const packs = discoverSkins({pluginDir:PLUGIN_DIR,skinPacksDir});
    assert.equal(resolveActiveSkinId('auto',{slot:'late_night',localDateKey:'2026-01-01',isNoonWindow:false,greetingScene:null,greetingDateKey:null},packs),'second');
    const now = new Date(2026,5,2,14).getTime();
    f.hook({event:'PreToolUse',state:'coding',updatedAt:now,eventId:'coding'});
    const engine = await createCompanionEngine({paths:{...f.paths,skinPacksDir},skin:'first',enableQuotaPolling:false,claimGreeting:()=>false});
    assert.equal(engine.tick(now).pose,'coding');
    f.hook({event:'PreToolUse',state:'reading',updatedAt:now+10,eventId:'reading'});
    let snap = engine.tick(now+10);
    assert.equal(snap.pendingPose,'reading');
    assert.match(snap.pendingFramePaths[0],/first\/reading.png$/);
    engine.setSkin('second',now+11);
    snap = engine.tick(now+11);
    assert.match(snap.pendingFramePaths[0],/second\/reading.png$/);
    assert.ok(displayWidth(formatHeader(snap,40))<=40);
    assert.match(formatHeader(snap,40),/☾/);
    const kitty = createKittyRenderer({readFile:()=>Buffer.from('image')});
    kitty.preloadFrame(join(skinPacksDir,'first','reading.png'));
    assert.equal(kitty.isCached(join(skinPacksDir,'second','reading.png')),false);
    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('pinned petting never increments affection without a manual pet', async () => {
  for (const mode of /** @type {const} */ (['loop-end', 'immediate'])) {
    const f = loopFixture();
    try {
      f.paths.tuiConfigPath = join(f.paths.runtimeDir, 'tui-config.json');
      const engine = await createCompanionEngine({ paths: f.paths, transitionMode: mode });
      const t = Date.now();
      engine.selectPose('petting', { mode: 'loop' }, t);
      for (let i = 0; i < 30; i++) {
        const snap = engine.tick(t + i * 1000);
        assert.equal(snap.pose, 'petting');
        assert.equal(snap.config.petCount, 0);
      }
      engine.handleAction('pet', t + 30000);
      assert.equal(engine.tick(t + 30000).config.petCount, 1);
      assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath, 'utf8')).petCount, 1);
    } finally { f.cleanup(); }
  }
});

test('sweat label and picker search match the new wording', async () => {
  const f = loopFixture();
  try {
    const engine = await createCompanionEngine({ paths: f.paths });
    const sweat = engine.actions.find(action => action.id === 'sweat');
    assert.ok(sweat);
    assert.equal(actionLabel('ko', sweat), '열심히 다듬는 중');
    const items = buildPosePickerItems(engine.actions, 'ko', key => key);
    for (const query of ['열심히', '다듬', 'sweat']) assert.ok(filterPosePickerItems(items, query).some(item => item.id === 'sweat'));
    const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
    assert.equal(new Set(quotes.states.sweat).size, 10);
    assert.equal(new Set(quotes.workPoke.sweat).size, 2);
  } finally { f.cleanup(); }
});

test('idle ambient excludes work without disabling manual or hook work', async () => {
  const f = loopFixture();
  try {
    const engine = await createCompanionEngine({ paths: f.paths, random: () => 0.5 });
    const ambient = filterIdleAmbientActions(engine.actions);
    assert.deepEqual(ambient.map(a => a.id).sort(), ['coffee', 'proud', 'music', 'waiting', 'magic', 'spin', 'wave', 'edge_peek', 'morning_stretch', 'noon_wrist_stretch', 'evening_lamp', 'bedtime_blanket', 'planet_flick', 'head_tilt_wait', 'quota_half'].sort());
    assert.ok(ambient.every(a => a.group !== 'work'));
    const forbidden = new Set(['thinking', 'coding', 'reading', 'searching', 'notes', 'wrench', 'holo_desk', 'holo_panels']);
    const t = Date.now();
    for (let i = 0; i < 1000; i++) assert.ok(!forbidden.has(engine.tick(t + i * 1000).pose));
    for (const id of ['reading', 'notes']) {
      engine.selectPose(id, { mode: 'loop' }, t + 1000000);
      assert.equal(engine.tick(t + 1000000).pose, id);
    }
    engine.handleAction('auto', t + 1000001);
    f.hook({ event: 'PreToolUse', state: 'reading', updatedAt: t + 1000002, eventId: 'read' });
    assert.equal(engine.tick(t + 1005002).pose, 'reading');
  } finally { f.cleanup(); }
});

test('new explicit idle telemetry cancels only matching older hook work', async () => {
  const t = Date.now();
  const hook = { updatedAt: t, conversationId: 'conv' };
  for (const state of ['idle', ' WAITING ', 'ready']) assert.equal(isTelemetryCancellingHookWork(hook, { agent_state: state, updatedAt: t + 1, session_id: 'conv' }), true);
  for (const telemetry of [
    { agent_state: 'idle', updatedAt: t },
    { agent_state: 'idle', updatedAt: t - 1 },
    { agent_state: 'idle', updatedAt: t + 1, conversation_id: 'other' },
    { updatedAt: t + 1, conversation_id: 'conv', context_window: {} },
    { agent_state: 'idle', updatedAt: NaN }
  ]) assert.equal(isTelemetryCancellingHookWork(hook, telemetry), false);
  for (const mode of /** @type {const} */ (['loop-end', 'immediate'])) {
    for (const payload of [
      { agent_state: 'idle', updatedAt: t },
      { agent_state: 'idle', updatedAt: t - 1 },
      { agent_state: 'idle', updatedAt: t + 1, conversation_id: 'other' },
      { updatedAt: t + 1, conversation_id: 'conv', context_window: {} },
      { agent_state: 'idle', updatedAt: t + 1, conversation_id: 'conv' }
    ]) {
      const f = loopFixture();
      try {
        f.hook({ event: 'PreToolUse', state: 'coding', tool: 'Read', updatedAt: t, eventId: 'work' });
        const engine = await createCompanionEngine({ paths: f.paths, transitionMode: mode });
        assert.equal(engine.tick(t).isAgentWorking, true);
        writeJsonAtomic(f.paths.telemetryPath, payload);
        const snap = engine.tick(t + 1);
        const cancelled = payload.agent_state === 'idle' && payload.updatedAt > t && payload.conversation_id === 'conv';
        assert.equal(snap.isAgentWorking, !cancelled);
        if (cancelled) {
          assert.equal(snap.tool, null);
          assert.equal(snap.pose, 'idle');
        } else assert.equal(snap.tool, 'Read');
      } finally { f.cleanup(); }
    }
  }
});

test('Korean dialogue excludes whiskers and ordinary footer contains only help', () => {
  const quotes = readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8');
  assert.doesNotMatch(quotes, /수염|whisker/i);
  for (const [lang, expected] of /** @type {const} */ ([['ko', '?:도움말'], ['en', '?:help'], ['ja', '?:ヘルプ'], ['zh', '?:帮助']])) {
    assert.equal(translate(lang, 'tui.hint.wide'), expected);
    assert.equal(translate(lang, 'tui.hint.narrow'), expected);
  }
});

test('completion one-shots use work-done quotes and respect Korean overrides', async () => {
  const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
  for (const mode of /** @type {const} */ (['loop-end', 'immediate'])) for (const pose of ['proud', 'spin']) for (const custom of [false, true]) {
    const f = loopFixture();
    try {
      const now = Date.now();
      if (custom) writeJsonAtomic(f.paths.customQuotesPath, { languages: { ko: { states: { [pose]: ['커스텀 완료 대사'] } } } });
      const engine = await createCompanionEngine({ paths: f.paths, language: 'ko', transitionMode: mode });
      engine.selectPose(pose, { mode: 'loop' }, now);
      let snap = engine.tick(now);
      assert.equal(snap.pose, pose);
      assert.ok((custom ? ['커스텀 완료 대사'] : quotes.states[pose].map((/** @type {string} */ q) => formatPlayerDialogue(q, ''))).includes(snap.bubble?.text), `${mode} ${pose} ${custom}: ${snap.bubble?.text}`);
      engine.selectPose('auto', {}, now + 1);
      f.hook({ event: 'Stop', state: pose, updatedAt: now + 2, until: now + 30000, eventId: 'stop' });
      snap = engine.tick(now + 5001);
      if (snap.pose !== pose || !snap.bubble || !(custom ? ['커스텀 완료 대사'] : quotes.workDone[pose].map((/** @type {string} */ q) => formatPlayerDialogue(q, ''))).includes(snap.bubble.text)) snap = engine.tick(now + 10002);
      assert.equal(snap.pose, pose);
      assert.ok((custom ? ['커스텀 완료 대사'] : quotes.workDone[pose].map((/** @type {string} */ q) => formatPlayerDialogue(q, ''))).includes(snap.bubble?.text), `${mode} ${pose}: ${snap.bubble?.text}`);
    } finally { f.cleanup(); }
  }
});

test('local sleep and idle time boundaries and picker aliases', async () => {
  const at = (/** @type {number} */ h, /** @type {number} */ m) => new Date(2026, 5, 8, h, m).getTime();
  for (const [h, m, variant] of /** @type {const} */ ([[5,59,'doze'],[6,0,'nap'],[17,59,'nap'],[18,0,'doze']])) assert.equal(getSleepVariant(at(h,m)), variant);
  for (const [h, m, slot] of /** @type {const} */ ([[0,0,'midnight'],[0,59,'midnight'],[1,0,'dawn'],[5,59,'dawn'],[6,0,'morning'],[8,59,'morning'],[9,0,'forenoon'],[11,59,'forenoon'],[12,0,'noon'],[12,29,'noon'],[12,30,'lunch'],[13,59,'lunch'],[14,0,'afternoon'],[17,59,'afternoon'],[18,0,'evening'],[20,59,'evening'],[21,0,'night'],[23,59,'night']])) assert.equal(getIdleTimeSlot(at(h,m)), slot);
  const f = loopFixture();
  try {
    const engine = await createCompanionEngine({ paths: f.paths });
    const action = engine.actions.find(a => a.id === 'sleeping');
    assert.ok(action);
    assert.equal(actionLabel('ko', action, at(6,0)), '낮잠 자는 중');
    assert.equal(actionLabel('ko', action, at(18,0)), '꾸벅꾸벅');
    const items = buildPosePickerItems(engine.actions, 'ko', key => key, at(18,0));
    for (const query of ['낮잠', '꾸벅', '꾸벅꾸벅']) assert.ok(filterPosePickerItems(items, query).some(item => item.id === 'sleeping'));
  } finally { f.cleanup(); }
});

test('sleep wake and drag use sleep-specific dialogues at both times', async () => {
  const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
  for (const hour of [10, 22]) {
    const f = loopFixture();
    try {
      const t = new Date(2030, 5, 8, hour, 0).getTime();
      const engine = await createCompanionEngine({ paths: f.paths, language: 'ko' });
      engine.selectPose('sleeping', {}, t);
      assert.equal(engine.tick(t).pose, 'sleeping');
      engine.handleAction('pet', t + 10);
      const wake = engine.tick(t + 10);
      assert.equal(wake.pose, 'wave');
      const wakePool = hour === 10 ? quotes.sleep.wake.nap : quotes.sleep.wake.doze;
      assert.ok(wakePool.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(wake.bubble?.text));
      engine.selectPose('sleeping', {}, t + 20);
      engine.tick(t + 20);
      engine.beginGrab(t + 21);
      let held = engine.tick(t + 21);
      assert.equal(held.pose, 'dangling');
      assert.ok(quotes.drag.grabbed.sleeping.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(held.bubble?.text));
      assert.equal(engine.refreshGrabBubble(t + 3021), true);
      held = engine.tick(t + 3021);
      assert.ok(quotes.drag.grabbed.sleeping.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(held.bubble?.text));
      engine.endGrab(t + 3022);
      const drop = engine.tick(t + 3022);
      assert.equal(drop.pose, 'pout_turn');
      assert.ok(quotes.drag.droppedSleeping.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(drop.bubble?.text));
      engine.selectPose('idle', {}, t + 3023);
      engine.tick(t + 3023); engine.beginGrab(t + 3024);
      assert.ok(quotes.drag.grabbed.idle.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(engine.tick(t + 3024).bubble?.text));
    } finally { f.cleanup(); }
  }
});

test('sleep startle plays one error loop for work in both modes and pin states', async () => {
  const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
  for (const mode of /** @type {const} */ (['immediate', 'loop-end'])) for (const pinned of [false, true]) for (const hour of [10, 22]) {
    const f = loopFixture();
    try {
      const base = new Date(2030, 5, 8, hour, 0).getTime();
      const engine = await createCompanionEngine({ paths: f.paths, language: 'ko', transitionMode: mode });
      if (pinned) { engine.selectPose('sleeping', {}, base); engine.tick(base); }
      else { engine.tick(base); engine.tick(base + 301000); engine.tick(base + 306000); }
      const t = pinned ? base + 100 : base + 306100;
      assert.equal(engine.tick(t - 1).pose, 'sleeping');
      f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t, eventId: 'work', turnId: 'turn' });
      const startled = engine.tick(t);
      assert.equal(startled.pose, 'error'); assert.equal(startled.poseLabel, '화들짝 기상!');
      assert.ok(quotes.sleep.startledWork.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(startled.bubble?.text));
      assert.equal(engine.tick(t + 4900).pose, 'error');
      const working = engine.tick(t + 5000);
      assert.ok(['coding', 'holo_desk', 'holo_panels'].includes(working.pose));
      assert.equal(working.bubble?.id, 'sleep-startle');
    } finally { f.cleanup(); }
  }
});

test('sleep pose and quote update across the nap-to-doze boundary', async () => {
  const f = loopFixture();
  try {
    const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
    const nap = new Date(2030, 5, 8, 17, 59).getTime();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'ko' });
    engine.selectPose('sleeping', {}, nap);
    engine.tick(nap);
    const day = engine.tick(nap + 5000);
    assert.equal(day.poseLabel, '낮잠 자는 중');
    const night = engine.tick(nap + 60000);
    assert.equal(night.poseLabel, '꾸벅꾸벅');
    assert.ok(quotes.sleep.doze.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(night.bubble?.text));
  } finally { f.cleanup(); }
});

test('idle time selection uses 40 percent and respects Korean custom states', async () => {
  const f = loopFixture();
  const originalRandom = Math.random;
  try {
    const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
    const now = new Date(2030, 5, 8, 10, 0).getTime();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'ko' });
    engine.selectPose('sleeping', {}, now); engine.tick(now);
    Math.random = () => 0;
    engine.selectPose('idle', {}, now + 1);
    const timed = engine.tick(now + 1);
    assert.ok(quotes.idleByTime.forenoon.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(timed.bubble?.text));
    engine.selectPose('sleeping', {}, now + 2); engine.tick(now + 2);
    Math.random = () => 0.4;
    engine.selectPose('idle', {}, now + 3);
    assert.ok(quotes.states.idle.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(engine.tick(now + 3).bubble?.text));
    writeJsonAtomic(f.paths.customQuotesPath, { languages: { ko: { states: { idle: ['고유 대기'], sleeping: ['고유 수면'] } } } });
    Math.random = () => 0;
    const night = new Date(2030, 5, 8, 22, 0).getTime();
    const sleepingLines = new Set();
    const idleLines = new Set();
    for (let i = 0; i < 40; i++) {
      engine.selectPose('sleeping', {}, night + i * 2);
      sleepingLines.add(engine.tick(night + i * 2).bubble?.text);
      engine.selectPose('idle', {}, night + i * 2 + 1);
      idleLines.add(engine.tick(night + i * 2 + 1).bubble?.text);
    }
    assert.ok(sleepingLines.has('고유 수면'));
    assert.ok(idleLines.has('고유 대기'));
    for (const line of quotes.sleep.doze) assert.ok(!sleepingLines.has(formatPlayerDialogue(line, '')));
    for (const line of quotes.idleByTime.night) assert.ok(!idleLines.has(formatPlayerDialogue(line, '')));
  } finally { Math.random = originalRandom; f.cleanup(); }
});

test('actual hook errors do not trigger sleep startle', async () => {
  for (const mode of /** @type {const} */ (['immediate', 'loop-end'])) {
    const f = loopFixture();
    try {
      const now = Date.now();
      const engine = await createCompanionEngine({ paths: f.paths, language: 'ko', transitionMode: mode });
      engine.selectPose('sleeping', {}, now); engine.tick(now);
      f.hook({ event: 'PostToolUseFailure', state: 'error', updatedAt: now + 1, errorUntil: now + 10000, eventId: 'error' });
      const snap = engine.tick(now + 1);
      assert.notEqual(snap.poseLabel, '화들짝 기상!');
      assert.notEqual(snap.bubble?.id, 'sleep-startle');
    } finally { f.cleanup(); }
  }
});

test('selection uses linear display columns, skips sprite rows and preserves graphemes', () => {
  assert.deepEqual(normalizeSelection(9, 4, 2, 1), { startCol: 2, startRow: 1, endCol: 9, endRow: 4 });
  assert.deepEqual(normalizeSelection(8, 1, 2, 1), { startCol: 2, startRow: 1, endCol: 8, endRow: 1 });
  assert.deepEqual(normalizeSelection(-3, 0, 2.9, 3.9), { startCol: 1, startRow: 1, endCol: 2, endRow: 3 });
  const rows = new Map([[1, 'abcde  '], [2, '중간  '], [20, '끝 🐈 xyz  ']]);
  assert.equal(extractSelectedText(rows, { startCol: 2, startRow: 1, endCol: 4, endRow: 1 }), 'bcd');
  assert.equal(extractSelectedText(rows, { startCol: 3, startRow: 1, endCol: 5, endRow: 20 }), 'cde\n중간\n끝 🐈');
  assert.equal(extractSelectedText(rows, { startCol: 2, startRow: 2, endCol: 2, endRow: 2 }), '중');
  assert.equal(extractSelectedText(rows, { startCol: 5, startRow: 20, endCol: 5, endRow: 20 }), '🐈');
  assert.equal(highlightRowLine('A한🐈Z', 3, 4), 'A\x1b[7m한🐈\x1b[27mZ');
  assert.equal(highlightRowLine('hello', 12, 20), 'hello');
  assert.equal(highlightRowLine('abcd', 3, 2), 'a\x1b[7mbc\x1b[27md');
});

test('OSC 52 respects UTF-8 boundaries and clipboard copy is best effort', async () => {
  for (let max = 0; max <= 12; max++) {
    const seq = buildOsc52Sequence('가🐈나', max);
    assert.ok(seq.startsWith('\x1b]52;c;') && seq.endsWith('\x07'));
    const bytes = Buffer.from(seq.slice(7, -1), 'base64');
    assert.ok(bytes.length <= max);
    assert.ok(!bytes.toString('utf8').includes('\ufffd'));
  }
  let output = '';
  const stdout = new Writable({ write(chunk, _encoding, cb) { output += chunk.toString(); cb(); } });
  let input = ''; let spawned = 0;
  /** @type {import('node:child_process').SpawnOptions | undefined} */
  let options;
  const child = new EventEmitter();
  const stdin = new Writable({ write(chunk, _encoding, cb) { input += chunk.toString(); cb(); } });
  /** @param {string} command @param {string[]} args @param {import('node:child_process').SpawnOptions} opts */
  function spawnMock(command, args, opts) {
    assert.equal(command, 'wl-copy'); assert.deepEqual(args, []); options = opts; spawned++;
    return Object.assign(child, { stdin, kill() {} });
  }
  const fakeSpawn = /** @type {typeof import('node:child_process').spawn} */ (/** @type {unknown} */ (spawnMock));
  assert.equal(copyToClipboard('', { stdout, env: { WAYLAND_DISPLAY: 'wayland-0' }, spawnImpl: fakeSpawn }), false);
  assert.equal(output, ''); assert.equal(spawned, 0);
  assert.equal(copyToClipboard('hello', { stdout, env: {}, spawnImpl: fakeSpawn }), true);
  assert.equal(spawned, 0); assert.equal(output, buildOsc52Sequence('hello'));
  assert.equal(copyToClipboard('안녕🐈', { stdout, env: { WAYLAND_DISPLAY: 'wayland-0' }, spawnImpl: fakeSpawn }), true);
  assert.equal(spawned, 1); assert.deepEqual(options?.stdio, ['pipe', 'ignore', 'ignore']);
  assert.equal(input, '안녕🐈'); assert.equal(stdin.writableEnded, true);
  child.emit('error', new Error('ENOENT'));
  const throwing = /** @type {typeof import('node:child_process').spawn} */ (/** @type {unknown} */ (() => { throw new Error('ENOENT'); }));
  assert.equal(copyToClipboard('x', { stdout, env: { WAYLAND_DISPLAY: 'yes' }, spawnImpl: throwing }), true);
  const missing = /** @type {typeof import('node:child_process').spawn} */ (/** @type {unknown} */ (() => spawn('/no-such-wl-copy', [], { stdio: ['pipe', 'ignore', 'ignore'] })));
  assert.equal(copyToClipboard('x', { stdout, env: { WAYLAND_DISPLAY: 'yes' }, spawnImpl: missing }), true);
  await new Promise(resolve => setTimeout(resolve, 30));
});

test('TUI highlights, shrinks, copies and cancels text selection', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-select-'));
  try {
    const child = spawn(process.execPath, ['bin/gemini-chan-tui.mjs', '--renderer', 'halfblock', '--lang', 'en'], {
      env: { ...process.env, WAYLAND_DISPLAY: '', GEMINI_CHAN_PLUGIN_DIR: PLUGIN_DIR, GEMINI_CHAN_DATA_DIR: dir, GEMINI_CHAN_CACHE_DIR: join(dir, 'frames') }
    });
    let output = ''; let sent = false;
    child.stdout.on('data', chunk => {
      output += chunk.toString();
      if (!sent) {
        sent = true;
        child.stdin.write('x\x1b[<0;1;1M\x1b[<32;15;2M\x1b[<32;8;1M\x1b[<0;8;1m\x1b[<0;1;1M\x1b[<32;8;1M?q');
      }
    });
    const timeout = setTimeout(() => child.kill(), 10000);
    const status = await new Promise(resolve => child.on('close', resolve));
    clearTimeout(timeout);
    assert.equal(status, 0);
    const firstHighlight = output.indexOf('\x1b[7m');
    assert.ok(firstHighlight >= 0);
    assert.ok(output.indexOf('\x1b[2;1H\x1b[2K', firstHighlight) > firstHighlight, 'shrinking restores the bubble row');
    assert.equal(output.split('\x1b]52;c;').length - 1, 1, 'cancelling must not copy');
    assert.ok(output.includes('Copied ('));
    assert.ok(output.includes(TERMINAL_RESTORE_SEQ));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('copy and compact mouse help are localized in four languages', () => {
  for (const lang of /** @type {const} */ (['ko', 'en', 'ja', 'zh'])) {
    assert.ok(translate(lang, 'tui.copy.done', { n: 12 }).includes('12'));
    const help = translate(lang, 'tui.help.mouse');
    assert.ok(help.includes('x ') && !help.includes('\n') && displayWidth(help) <= 42);
    const lines = formatHelpLines(40, 16, key => translate(lang, key));
    assert.equal(lines.length, 16);
    assert.ok(lines.every(line => displayWidth(line) <= 40));
    assert.ok(lines.some(line => line.includes('x ')));
  }
});

test('anchored geometry clamps, preserves defaults and invalidates renderer placement caches', () => {
  const box = { row: 6, col: 1, availCols: 40, availRows: 20, srcWidth: 256, srcHeight: 256, scale: /** @type {const} */ ('1x') };
  assert.deepEqual(computeSpritePlacement(box), computeSpritePlacement({ ...box, anchor: null }));
  const center = computeSpritePlacement({ ...box, anchor: { col: 20, row: 10 } });
  assert.equal(center.leftCol, 20 - Math.floor(center.imgCols / 2));
  assert.equal(center.topRow, 10);
  const low = computeSpritePlacement({ ...box, anchor: { col: -100, row: -100 } });
  const high = computeSpritePlacement({ ...box, anchor: { col: 1000, row: 1000 } });
  assert.deepEqual([low.imgCols, low.imgRows], [0, 0]);
  assert.deepEqual([high.imgCols, high.imgRows], [0, 0]);
  const kitty = createKittyRenderer({ readFile: () => Buffer.from('png') });
  const kittyBox = { row: 6, col: 1, cols: 40, rows: 20 };
  const left = kitty.renderFrame('/a', kittyBox, { layout: { align: 'center', clipRightRatio: 0, scale: '1x', anchor: { col: 1, row: 6 } } });
  const right = kitty.renderFrame('/a', kittyBox, { layout: { align: 'center', clipRightRatio: 0, scale: '1x', anchor: { col: 40, row: 20 } } });
  assert.notEqual(left.leftCol, right.leftCol);
  assert.ok(right.sequence.includes(`\x1b[${right.topRow};${right.leftCol}H`));
  assert.ok(right.sequence.includes('\x1b_Ga=d,d=i,'));
  const half = createHalfblockRenderer();
  const png = join(PLUGIN_DIR, 'assets/states/idle_01.png');
  const a = half.renderFrame(png, 40, 20, { align: 'center', clipRightRatio: 0, scale: '1x', anchor: { col: 0, row: 0 } });
  const b = half.renderFrame(png, 40, 20, { align: 'center', clipRightRatio: 0, scale: '1x', anchor: { col: 39, row: 14 } });
  assert.notDeepEqual(a, b);
  assert.equal(half.renderFrame(png, 40, 20, { align: 'center', clipRightRatio: 0, scale: '1x', anchor: { col: 0, row: 0 } }), a);
});

test('grab holds during idle and work, refreshes quotes and drops for one cycle', async () => {
  const quotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
  for (const pool of [quotes.drag.grabbed.idle, quotes.drag.grabbed.work, quotes.drag.dropped]) assert.ok(new Set(pool).size >= 6);
  for (const working of [false, true]) {
    const f = loopFixture();
    try {
      const now = Date.now();
      if (working) f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: now, eventId: 'work' });
      const engine = await createCompanionEngine({ paths: f.paths, language: 'ko' });
      const before = engine.tick(now);
      if (working) assert.equal(before.pose, 'coding');
      assert.deepEqual(engine.beginGrab(now + 1), { grabbing: true });
      const hold = engine.tick(now + 1);
      assert.equal(hold.pose, 'dangling');
      const pool = working ? quotes.drag.grabbed.work : quotes.drag.grabbed.idle;
      assert.ok(pool.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(hold.bubble?.text));
      assert.equal(engine.refreshGrabBubble(now + 3000), false);
      assert.equal(engine.refreshGrabBubble(now + 3001), true);
      assert.notEqual(engine.tick(now + 3001).bubble?.text, hold.bubble?.text);
      assert.deepEqual(engine.endGrab(now + 3002), { dropped: true });
      const dropped = engine.tick(now + 3002);
      assert.equal(dropped.pose, 'pout_turn');
      assert.ok(quotes.drag.dropped.map((/** @type {string} */ q) => formatPlayerDialogue(q, '')).includes(dropped.bubble?.text));
      const resumed = engine.tick(now + 8002);
      if (working) {
        assert.equal(resumed.isAgentWorking, true);
        assert.ok(['coding', 'holo_desk', 'holo_panels'].includes(resumed.pose));
      } else assert.equal(resumed.pose, 'idle');
      assert.deepEqual(engine.endGrab(now + 8003), { dropped: false });
    } finally { f.cleanup(); }
  }
});

test('grab dialogue stays appropriate through long holds, language changes and bubble toggles', async () => {
  const f = loopFixture();
  try {
    const now = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'ko' });
    engine.tick(now);
    engine.beginGrab(now + 1);
    assert.equal(engine.tick(now + 65000).pose, 'dangling');
    assert.ok(engine.tick(now + 65000).bubble?.text);
    engine.handleAction('cycle_language', now + 65001);
    assert.equal(engine.tick(now + 65001).bubble?.text, translate('en', 'tui.drag.grabbedIdle'));
    engine.handleAction('toggle_bubbles', now + 65002);
    engine.handleAction('toggle_bubbles', now + 65003);
    assert.equal(engine.tick(now + 65003).bubble?.text, translate('en', 'tui.drag.grabbedIdle'));
    engine.endGrab(now + 65004);
    assert.equal(engine.tick(now + 65004).bubble?.text, translate('en', 'tui.drag.dropped'));
  } finally { f.cleanup(); }
});

test('gesture controller routes clicks on release and transitions through grab and selection', () => {
  const layout = computeLayout(80, 24);
  const gesture = createMouseGestureController();
  /** @param {import('../src/types.d.ts').MouseEventKind} kind @param {number} row @param {number} [col] @param {import('../src/types.d.ts').MouseButton} [button] @returns {import('../src/types.d.ts').MouseInputEvent} */
  const ev = (kind, row, col = 10, button = 'left') => ({ type: 'mouse', button, kind, row, col, shift: false, alt: false, ctrl: false });
  const bottom = layout.spriteStartRow + layout.spriteRows;
  for (const [row, zone] of /** @type {[number, import('../src/types.d.ts').MouseZone][]} */ ([[1, 'header'], [2, 'bubble'], [layout.spriteStartRow, 'sprite'], [bottom, 'metrics'], [bottom + layout.metricsCount, 'footer'], [layout.rows + 1, 'none']])) assert.equal(resolveMouseZone(row, layout), zone);
  for (const row of [1, layout.spriteStartRow]) {
    assert.deepEqual(gesture.handleEvent(ev('press', row), layout), []);
    assert.deepEqual(gesture.handleEvent(ev('drag', row), layout), []);
    assert.deepEqual(gesture.handleEvent(ev('release', row), layout), [{ type: 'click', event: ev('press', row) }]);
  }
  const row = layout.spriteStartRow;
  gesture.handleEvent(ev('press', row), layout);
  assert.deepEqual(gesture.handleEvent(ev('drag', row, 11), layout), [{ type: 'grab_start', col: 11, row }]);
  assert.deepEqual(gesture.handleEvent(ev('drag', row, 12), layout), [{ type: 'grab_move', col: 12, row }]);
  assert.deepEqual(gesture.handleEvent(ev('release', row, 12), layout), [{ type: 'grab_end', col: 12, row }]);
  for (const textRow of [1, 2, bottom, bottom + layout.metricsCount]) {
    gesture.handleEvent(ev('press', textRow), layout);
    assert.deepEqual(gesture.handleEvent(ev('drag', textRow, 11), layout), [{ type: 'select_start', startCol: 10, startRow: textRow, endCol: 11, endRow: textRow }]);
    assert.deepEqual(gesture.handleEvent(ev('drag', textRow, 12), layout), [{ type: 'select_move', startCol: 10, startRow: textRow, endCol: 12, endRow: textRow }]);
    assert.deepEqual(gesture.handleEvent(ev('release', textRow, 12), layout), [{ type: 'select_end', startCol: 10, startRow: textRow, endCol: 12, endRow: textRow }]);
  }
  gesture.handleEvent(ev('press', row), layout);
  gesture.handleEvent(ev('drag', row, 11), layout);
  assert.deepEqual(gesture.reset(), [{ type: 'grab_end' }]);
  gesture.handleEvent(ev('press', 1), layout);
  gesture.handleEvent(ev('drag', 1, 11), layout);
  assert.deepEqual(gesture.reset(), [{ type: 'select_cancel' }]);
  assert.deepEqual(gesture.getState(), { phase: 'idle' });
  for (const event of [ev('press', row, 10, 'right'), ev('press', row, 10, 'middle'), ev('wheel', row, 10, 'wheel_up')]) assert.deepEqual(gesture.handleEvent(event, layout), [{ type: 'passthrough', event }]);
  gesture.handleEvent(ev('press', row), layout);
  gesture.handleEvent(ev('drag', row, 11), layout);
  assert.deepEqual(gesture.handleEvent(ev('press', 1), layout), [{ type: 'grab_end' }]);
  assert.equal(gesture.getState().phase, 'pending');
});

test('release-routed pet clicks retain pet streak and sleeping wake behavior', async () => {
  const f = loopFixture();
  try {
    const layout = computeLayout(80, 24);
    const gesture = createMouseGestureController();
    /** @type {import('../src/types.d.ts').MouseInputEvent} */
    const press = { type: 'mouse', button: 'left', kind: 'press', row: layout.spriteStartRow, col: 10, shift: false, alt: false, ctrl: false };
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    const t = Date.now();
    engine.tick(t);
    /** @param {number} at */
    function click(at) {
      assert.deepEqual(gesture.handleEvent(press, layout), []);
      for (const effect of gesture.handleEvent({ ...press, kind: 'release' }, layout)) {
        if (effect.type !== 'click') continue;
        const result = resolveMouseAction({ mouseEvent: effect.event, layout, snap: engine.tick(at) });
        if (result?.type === 'action') engine.handleAction(result.action, at);
      }
      return engine.tick(at);
    }
    assert.equal(click(t + 10).config.petCount, 1);
    for (let i = 0; i < 3; i++) click(t + 110 + i);
    assert.equal(click(t + 114).pose, 'pout_turn');
    const f2 = loopFixture();
    try {
      const sleeping = await createCompanionEngine({ paths: f2.paths, language: 'en' });
      sleeping.selectPose('sleeping', {}, t);
      assert.equal(sleeping.tick(t).pose, 'sleeping');
      const at = t + 10;
      gesture.handleEvent(press, layout);
      for (const effect of gesture.handleEvent({ ...press, kind: 'release' }, layout)) {
        if (effect.type !== 'click') continue;
        const result = resolveMouseAction({ mouseEvent: effect.event, layout, snap: sleeping.tick(at) });
        if (result?.type === 'action') sleeping.handleAction(result.action, at);
      }
      assert.equal(sleeping.tick(at).pose, 'wave');
    } finally { f2.cleanup(); }
  } finally { f.cleanup(); }
});

test('TUI does not pet on drag but pets once on left release', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-gesture-tui-'));
  try {
    const child = spawn(process.execPath, ['bin/gemini-chan-tui.mjs', '--renderer', 'halfblock', '--lang', 'en'], {
      env: { ...process.env, GEMINI_CHAN_PLUGIN_DIR: PLUGIN_DIR, GEMINI_CHAN_DATA_DIR: dir, GEMINI_CHAN_CACHE_DIR: join(dir, 'frames') }
    });
    let sent = false;
    child.stdout.on('data', () => {
      if (!sent) {
        sent = true;
        child.stdin.write('x\x1b[<0;12;6M\x1b[<32;13;6M\x1b[<0;13;6m\x1b[<0;12;6M\x1b[<0;12;6mq');
      }
    });
    const timeout = setTimeout(() => child.kill(), 10000);
    const status = await new Promise(resolve => child.on('close', resolve));
    clearTimeout(timeout);
    assert.equal(status, 0);
    assert.equal(JSON.parse(readFileSync(join(dir, 'tui-config.json'), 'utf8')).petCount, 1);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('wheel gate coalesces bursts using a sliding quiet window', () => {
  const gate = createWheelGate();
  assert.deepEqual([0, 100, 200, 350].map(now => gate.accept('scale', 'wheel_up', now)), [true, false, false, true]);
  assert.equal(gate.accept('scale', 'wheel_down', 360), true);
  assert.equal(gate.accept('quota', 'wheel_down', 370), true);
  assert.equal(gate.accept('quota', 'wheel_down', 371), false);
});

test('TUI gates wheel bursts, logs input, and flushes scale on quit', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-wheel-tui-'));
  try {
    const child = spawn(process.execPath, ['bin/gemini-chan-tui.mjs', '--renderer', 'halfblock', '--lang', 'en'], {
      env: { ...process.env, GEMINI_CHAN_PLUGIN_DIR: PLUGIN_DIR, GEMINI_CHAN_DATA_DIR: dir, GEMINI_CHAN_CACHE_DIR: join(dir, 'frames'), GEMINI_CHAN_DEBUG_INPUT: '1' }
    });
    let sent = false;
    child.stdout.on('data', () => {
      if (!sent) {
        sent = true;
        child.stdin.write(`x${'\x1b[<64;12;6M'.repeat(3)}q`);
      }
    });
    const timeout = setTimeout(() => child.kill(), 10000);
    const status = await new Promise(resolve => child.on('close', resolve));
    clearTimeout(timeout);
    assert.equal(status, 0);
    assert.equal(JSON.parse(readFileSync(join(dir, 'tui-config.json'), 'utf8')).scale, '1x');
    const entries = readFileSync(join(dir, 'input-debug.log'), 'utf8').trim().split('\n').map(line => JSON.parse(line));
    const wheels = entries.filter(entry => entry.events.mouseEvents?.length);
    assert.equal(wheels.length, 3);
    assert.ok(wheels.every(entry => entry.raw === '\\x1b[<64;12;6M'));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('pose picker wheel events are not gesture-gated', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-picker-wheel-'));
  try {
    const child = spawn(process.execPath, ['bin/gemini-chan-tui.mjs', '--renderer', 'halfblock', '--lang', 'en'], {
      env: { ...process.env, GEMINI_CHAN_PLUGIN_DIR: PLUGIN_DIR, GEMINI_CHAN_DATA_DIR: dir, GEMINI_CHAN_CACHE_DIR: join(dir, 'frames') }
    });
    let sent = false;
    child.stdout.on('data', () => {
      if (!sent) {
        sent = true;
        child.stdin.write(`xm${'\x1b[<65;12;6M'.repeat(3)}\rq`);
      }
    });
    const timeout = setTimeout(() => child.kill(), 10000);
    const status = await new Promise(resolve => child.on('close', resolve));
    clearTimeout(timeout);
    assert.equal(status, 0);
    assert.equal(JSON.parse(readFileSync(join(dir, 'tui-config.json'), 'utf8')).pinned, 'coding');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('input debug logger is opt-in, escapes control bytes, and respects its size cap', () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-input-log-'));
  try {
    const path = join(dir, 'nested', 'input-debug.log');
    createInputDebugLogger({ filePath: path }).log('\x1b[<0;1;1M', { actions: [] });
    assert.equal(existsSync(join(dir, 'nested')), false);
    const logger = createInputDebugLogger({ filePath: path, enabled: true, maxBytes: 1 });
    logger.log('\x1b\n\x7f한', { actions: ['pet'] });
    const lines = readFileSync(path, 'utf8').trim().split('\n');
    assert.equal(lines.length, 1);
    const record = JSON.parse(lines[0]);
    assert.equal(record.raw, '\\x1b\\x0a\\x7f한');
    assert.deepEqual(record.events, { actions: ['pet'] });
    assert.equal(typeof record.t, 'number');
    logger.log('extra', {});
    createInputDebugLogger({ filePath: path, enabled: true, maxBytes: 1 }).log('again', {});
    assert.equal(readFileSync(path, 'utf8').trim().split('\n').length, 1);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('header hit regions track displayed badges and stay within width', async () => {
  const f = loopFixture();
  try {
    const snap = (await createCompanionEngine({ paths: f.paths, language: 'en' })).tick();
    for (const toy of ['feather', 'yarn']) for (const autoMode of [true, false]) for (const renderer of ['kitty', 'halfblock']) for (const scale of /** @type {const} */ (['auto', '4x'])) for (const language of /** @type {const} */ (['ko', 'en', 'ja', 'zh'])) {
      const s = { ...snap, toy: { ...snap.toy, kind: /** @type {'feather' | 'yarn'} */ (toy) }, config: { ...snap.config, autoMode, renderer: /** @type {'kitty' | 'halfblock'} */ (renderer), scale, language } };
      for (const enabled of [true, false]) for (let cols = 1; cols <= 80; cols++) {
        const text = formatHeader(s, cols, true, enabled).replace(/\x1b\[[0-9;]*m/g, '');
        assert.ok(displayWidth(text) <= cols);
        const tags = { toy: toy === 'feather' ? '[WAND]' : '[YARN]', mode: autoMode ? '[AUTO]' : '[PIN]', renderer: renderer === 'kitty' ? '[KITTY]' : '[HALF]', scale: scale === 'auto' ? '[FIT]' : '[4X]', language: language.toUpperCase() };
        for (const region of computeHeaderHitRegions(s, cols, true, enabled)) {
          const tag = tags[region.id];
          const pos = text.lastIndexOf(tag);
          assert.ok(pos >= 0, `${region.id}: ${text}`);
          assert.equal(region.startCol, displayWidth(text.slice(0, pos)) + 1);
          assert.equal(region.endCol, region.startCol + displayWidth(tag) - 1);
        }
      }
      assert.ok(formatHeader(s, 80, true, false).includes('[M:OFF]'));
    }
  } finally { f.cleanup(); }
});

test('mouse action resolution handles header, modal and screen regions', async () => {
  const f = loopFixture();
  try {
    const snap = (await createCompanionEngine({ paths: f.paths, language: 'en' })).tick();
    const s = { ...snap, toy: { ...snap.toy, kind: /** @type {const} */ ('feather') } };
    const layout = computeLayout(80, 24);
    const state = createPosePickerState();
    const items = buildPosePickerItems([{ id: 'wave', oneShot: true }], 'en', key => translate('en', key));
    /** @type {import('../src/types.d.ts').MouseInputEvent} */
    const ev = { type: 'mouse', button: 'left', kind: 'press', row: 1, col: 1, shift: false, alt: false, ctrl: false };
    /** @param {Partial<import('../src/types.d.ts').MouseInputEvent>} mouseEvent @param {Partial<Parameters<typeof resolveMouseAction>[0]>} [extra] */
    const resolve = (mouseEvent, extra = {}) => resolveMouseAction({ mouseEvent: { ...ev, ...mouseEvent }, layout, snap: s, ...extra });
    const expected = { toy: 'cycle_toy', mode: 'open_pose_picker', renderer: 'toggle_renderer', scale: 'cycle_scale', language: 'cycle_language' };
    for (const region of computeHeaderHitRegions(s, 80)) assert.deepEqual(resolve({ col: region.startCol }), { type: 'action', action: expected[region.id] });
    const pinnedSnap = { ...s, config: { ...s.config, autoMode: false } };
    const mode = computeHeaderHitRegions(pinnedSnap, 80).find(r => r.id === 'mode');
    assert.ok(mode);
    assert.deepEqual(resolve({ col: mode.startCol }, { snap: pinnedSnap }), { type: 'action', action: 'auto' });
    for (let row = 2; row <= 5; row++) for (const showBubble of [true, false]) assert.deepEqual(resolve({ row }, { snap: { ...s, config: { ...s.config, showBubble } } }), { type: 'action', action: 'toggle_bubbles' });
    for (const [button, kind, action] of /** @type {[import('../src/types.d.ts').MouseButton, import('../src/types.d.ts').MouseEventKind, string][]} */ ([['left', 'press', 'pet'], ['right', 'press', 'play_toy'], ['middle', 'press', 'feed'], ['wheel_up', 'wheel', 'scale_up'], ['wheel_down', 'wheel', 'scale_down']])) assert.deepEqual(resolve({ row: layout.spriteStartRow, button, kind }), { type: 'action', action });
    const quota = layout.spriteStartRow + layout.spriteRows + 1;
    for (const [button, kind, action] of /** @type {[import('../src/types.d.ts').MouseButton, import('../src/types.d.ts').MouseEventKind, string][]} */ ([['left', 'press', 'cycle_quota_pool'], ['right', 'press', 'refresh_quota'], ['wheel_up', 'wheel', 'cycle_quota_pool'], ['wheel_down', 'wheel', 'cycle_quota_pool']])) assert.deepEqual(resolve({ row: quota, button, kind }), { type: 'action', action });
    assert.equal(resolve({ kind: 'release' }), null);
    assert.equal(resolve({}, { nameEditActive: true }), null);
    assert.deepEqual(resolve({}, { showHelp: true }), { type: 'action', action: 'toggle_help' });
    openPosePicker(state, items);
    const extra = { posePickerState: state, posePickerItems: items };
    assert.deepEqual(resolve({ kind: 'wheel', button: 'wheel_up' }, extra), { type: 'picker', event: { type: 'move', dir: 'up' } });
    assert.deepEqual(resolve({ row: layout.spriteStartRow + 1, col: 15 }, extra), { type: 'picker', event: { type: 'enter_insert', position: 'end' } });
    assert.deepEqual(resolve({ row: layout.spriteStartRow + 4, col: 15 }, extra), { type: 'picker', event: { type: 'select_index', index: 1, confirm: true } });
    assert.deepEqual(resolve({ row: layout.spriteStartRow + 4, col: 15, button: 'right' }, extra), { type: 'picker_item_toggle', index: 1, item: items[1] });
    assert.deepEqual(resolve({ row: 1 }, extra), { type: 'picker', event: { type: 'escape' } });
  } finally { f.cleanup(); }
});

test('mouse help, CLI and terminal restoration sequences', () => {
  assert.equal(MOUSE_ENABLE_SEQ, '\x1b[?1000h\x1b[?1002h\x1b[?1006h');
  assert.equal(MOUSE_DISABLE_SEQ, '\x1b[?1006l\x1b[?1002l\x1b[?1000l');
  assert.equal(TERMINAL_RESTORE_SEQ, `${MOUSE_DISABLE_SEQ}\x1b[?25h\x1b[?1049l\x1b[0m`);
  for (const lang of ['ko', 'en', 'ja', 'zh']) {
    const lines = formatHelpLines(40, 16, key => translate(lang, key));
    assert.equal(lines.length, 16);
    assert.ok(lines.every(line => displayWidth(line) <= 40));
    for (const text of ['u / g', 'w / e', 'x ', 'q / Ctrl+C']) assert.ok(lines.some(line => line.includes(text)), `${lang}: ${text}`);
  }
  const help = spawnSync(process.execPath, ['bin/gemini-chan-tui.mjs', '--help'], { encoding: 'utf8' });
  assert.equal(help.status, 0);
  assert.ok(help.stdout.includes('--no-mouse'));
  assert.equal(spawnSync(process.execPath, ['bin/gemini-chan-tui.mjs', '--unknown-flag']).status, 2);
});

test('TUI buffers split ESC mouse input in name editing and restores terminal on exit', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-mouse-tui-'));
  try {
    const child = spawn(process.execPath, ['bin/gemini-chan-tui.mjs', '--renderer', 'halfblock', '--lang', 'en'], {
      env: { ...process.env, GEMINI_CHAN_PLUGIN_DIR: PLUGIN_DIR, GEMINI_CHAN_DATA_DIR: dir, GEMINI_CHAN_CACHE_DIR: join(dir, 'frames') }
    });
    let output = '';
    let started = false;
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', data => {
      output += data;
      if (!started) {
        started = true;
        child.stdin.write('xn\x1b');
        setTimeout(() => child.stdin.write('[<0;12;8MAlice\rq'), 5);
      }
    });
    const timeout = setTimeout(() => child.kill(), 10000);
    const status = await new Promise(resolve => child.on('close', resolve));
    clearTimeout(timeout);
    assert.equal(status, 0);
    assert.equal(JSON.parse(readFileSync(join(dir, 'tui-config.json'), 'utf8')).playerName, 'Alice');
    assert.ok(output.includes(MOUSE_ENABLE_SEQ));
    assert.ok(output.includes(TERMINAL_RESTORE_SEQ));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('SGR mouse events parse buttons, modifiers, wheel and split chunks', () => {
  for (const [code, button] of /** @type {[number, import('../src/types.d.ts').MouseButton][]} */ ([[0, 'left'], [1, 'middle'], [2, 'right']])) {
    for (const [suffix, kind] of /** @type {[string, import('../src/types.d.ts').MouseEventKind][]} */ ([['M', 'press'], ['m', 'release']])) {
      assert.deepEqual(parseTerminalInput(`\x1b[<${code};12;8${suffix}`).mouseEvents, [{ type: 'mouse', button, kind, col: 12, row: 8, shift: false, alt: false, ctrl: false }]);
    }
  }
  for (const [code, button] of /** @type {[number, import('../src/types.d.ts').MouseButton][]} */ ([[64, 'wheel_up'], [65, 'wheel_down']])) {
    const event = parseTerminalInput(`\x1b[<${code + 28};7;4M`).mouseEvents[0];
    assert.deepEqual(event, { type: 'mouse', button, kind: 'wheel', col: 7, row: 4, shift: true, alt: true, ctrl: true });
  }
  for (const [code, button] of /** @type {[number, import('../src/types.d.ts').MouseButton][]} */ ([[32, 'left'], [33, 'middle'], [34, 'right']])) {
    assert.deepEqual(parseTerminalInput(`\x1b[<${code};10;5M`).mouseEvents, [{ type: 'mouse', button, kind: 'drag', col: 10, row: 5, shift: false, alt: false, ctrl: false }]);
  }
  for (const input of ['\x1b[<35;1;1M', '\x1b[<32;1;1m', '\x1b[<96;1;1M', '\x1b[<66;1;1M', '\x1b[<67;1;1M', '\x1b[<64;1;1m', '\x1b[<3;1;1m']) assert.deepEqual(parseTerminalInput(input).mouseEvents, []);
  const parser = createTerminalInputParser();
  assert.deepEqual(parser.feed('\x1b[<0;1').mouseEvents, []);
  assert.equal(parser.feed('2;8M').mouseEvents[0].col, 12);
  const picker = createTerminalInputParser();
  assert.deepEqual(picker.feedPicker('\x1b[<1;3;4M', 'insert').mouseEvents.map(event => event.button), ['middle']);
  const text = createTerminalInputParser();
  assert.deepEqual(text.feedText('hi\x1b[<0;1').textEvents, [{ type: 'insert', text: 'hi' }]);
  assert.deepEqual(text.feedText('2;8Mbye').textEvents, [{ type: 'insert', text: 'bye' }]);
  assert.deepEqual(parseKeyInput('xXrR'), ['toggle_mouse', 'toggle_mouse']);
});

test('scale steps clamp and persist, and notices expire', async () => {
  const f = loopFixture();
  try {
    const now = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en', scale: 'auto' });
    assert.equal(engine.handleAction('scale_down', now).scale, 'auto');
    for (const mode of ['1x', '2x', '3x', '4x', '5x', '6x', '6x']) assert.equal(engine.handleAction('scale_up', now).scale, mode);
    for (const mode of ['5x', '4x', '3x', '2x', '1x', 'auto', 'auto']) assert.equal(engine.handleAction('scale_down', now).scale, mode);
    assert.equal(existsSync(f.paths.tuiConfigPath), false);
    engine.flushPersist?.();
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath, 'utf8')).scale, 'auto');
    engine.showNotice('Mouse disabled', 'thought', now, 1000);
    assert.equal(engine.tick(now + 1).bubble?.text, 'Mouse disabled');
    assert.equal(engine.tick(now + 1).bubble?.style, 'thought');
    assert.notEqual(engine.tick(now + 1001).bubble?.text, 'Mouse disabled');
  } finally { f.cleanup(); }
});

test('scale persistence flushes once and immediate writes cancel pending debounce', async () => {
  const f = loopFixture();
  try {
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    engine.handleAction('scale_up');
    engine.handleAction('scale_up');
    assert.equal(existsSync(f.paths.tuiConfigPath), false);
    engine.flushPersist?.();
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath, 'utf8')).scale, '2x');
    engine.handleAction('scale_up');
    engine.handleAction('toggle_renderer');
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath, 'utf8')).scale, '3x');
    writeFileSync(f.paths.tuiConfigPath, 'sentinel');
    engine.flushPersist?.();
    await new Promise(resolve => setTimeout(resolve, 550));
    assert.equal(readFileSync(f.paths.tuiConfigPath, 'utf8'), 'sentinel');
  } finally { f.cleanup(); }
});

test('picker hit testing follows rendered geometry and select_index clamps and confirms', () => {
  /** @type {import('../src/types.d.ts').PosePickerEntry[]} */
  const items = [
    { kind: 'auto', id: 'auto', label: 'Auto', icon: 'A', oneShot: false },
    ...Array.from({ length: 12 }, (_, i) => ({ kind: /** @type {const} */ ('pose'), id: `pose${i}`, label: `Pose ${i}`, icon: 'P', oneShot: i === 3 }))
  ];
  const state = createPosePickerState();
  openPosePicker(state, items);
  const size = { cols: 80, rows: 8, spriteStartRow: 6 };
  /** @param {number} col @param {number} row */
  const hit = (col, row) => hitTestPosePicker(state, items, { ...size, col, row });
  assert.equal(hit(13, 7).region, 'outside');
  assert.equal(hit(15, 7).region, 'search');
  assert.equal(hit(14, 7).region, 'chrome');
  assert.equal(hit(15, 8).region, 'chrome');
  const itemHit = hit(15, 9);
  assert.equal(itemHit.region, 'item');
  if (itemHit.region === 'item') assert.equal(itemHit.index, 0);
  applyPosePickerEvent(state, { type: 'select_index', index: 4 }, items, 3);
  assert.equal(state.selectedIndex, 4);
  const scrolled = hit(15, 11);
  assert.equal(scrolled.region, 'item');
  if (scrolled.region === 'item') assert.equal(scrolled.index, 4);
  assert.equal(hit(15, 12).region, 'chrome');
  const result = applyPosePickerEvent(state, { type: 'select_index', index: 4, confirm: true }, items, 3);
  assert.deepEqual(result.selection, { kind: 'pose', id: 'pose3', mode: 'once' });
  assert.equal(state.active, false);
  openPosePicker(state, items);
  applyPosePickerEvent(state, { type: 'select_index', index: 999 }, items, 3);
  assert.equal(state.selectedIndex, items.length - 1);
  state.query = 'no match';
  assert.equal(applyPosePickerEvent(state, { type: 'select_index', index: 0, confirm: true }, items, 3).result, 'none');
  assert.equal(state.active, true);
  for (const lang of ['ko', 'en', 'ja', 'zh']) {
    assert.ok(displayWidth(translate(lang, 'tui.hint.narrow')) <= 40);
    for (const key of ['tui.help.mouse', 'tui.mouse.enabled', 'tui.mouse.disabled']) assert.notEqual(translate(lang, key), key);
  }
});

test('agent working status follows active hook and fresh non-error telemetry even when pinned', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(engine.tick(t).isAgentWorking, false);
    engine.selectPose('idle', {}, t + 1);
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 2, eventId: 'work' });
    const pinned = engine.tick(t + 2);
    assert.equal(pinned.pose, 'idle');
    assert.equal(pinned.isAgentWorking, true);
    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 3, eventId: 'stop', turnId: null });
    assert.equal(engine.tick(t + 3).isAgentWorking, false);
    for (const [i, state] of ['working', 'tool_use', 'reviewing'].entries()) {
      const updatedAt = t + 10 + i * 20000;
      writeJsonAtomic(f.paths.telemetryPath, { agent_state: state, updatedAt });
      assert.equal(engine.tick(updatedAt).isAgentWorking, true, state);
      assert.equal(engine.tick(updatedAt + 15000).isAgentWorking, false, `${state} stale`);
    }
    writeJsonAtomic(f.paths.telemetryPath, { agent_state: 'error', updatedAt: t + 70000 });
    assert.equal(engine.tick(t + 70000).isAgentWorking, false);
  } finally { f.cleanup(); }
});

/** Extract each visible ASCII/box cell and its active foreground escape. @param {string} line @returns {{char: string, color: string}[]} */
function foregroundCells(line) {
  const cells = [];
  let color = '';
  for (let i = 0; i < line.length; i++) {
    if (line[i] === '\x1b' && line[i + 1] === '[') {
      const end = line.indexOf('m', i);
      assert.ok(end >= 0);
      const seq = line.slice(i, end + 1);
      if (seq === '\x1b[0m') color = '';
      else if (seq.startsWith('\x1b[38;')) color = seq;
      i = end;
    } else cells.push({ char: line[i], color });
  }
  return cells;
}

/** @param {string} color @returns {number} */
function foregroundBrightness(color) {
  assert.ok(color.startsWith('\x1b[38;2;'), color);
  return color.slice(7, -1).split(';').map(Number).reduce((a, b) => a + b, 0);
}

test('working comet moves clockwise with a decaying gradient and bounded rows', async () => {
  const f = loopFixture();
  try {
    const snap = { ...(await createCompanionEngine({ paths: f.paths, language: 'en' })).tick(), isAgentWorking: true };
    const cols = 20;
    /** @param {number} now */
    const rowsAt = now => formatBubbleBox(snap, cols, null, now).map(foregroundCells);
    for (const now of [0, 990, 1320, 1452, 2706]) {
      for (const line of formatBubbleBox(snap, cols, null, now)) assert.equal(displayWidth(line), cols);
    }
    assert.equal(rowsAt(0)[0][0].color, '\x1b[38;2;241;245;255m');
    const top = rowsAt(990)[0];
    assert.ok(foregroundBrightness(top[15].color) > foregroundBrightness(top[14].color));
    assert.ok(foregroundBrightness(top[14].color) > foregroundBrightness(top[13].color));
    assert.equal(top[0].color, '\x1b[38;5;111m');
    assert.ok(rowsAt(1320)[1][cols - 1].color.startsWith('\x1b[38;2;'));
    assert.ok(rowsAt(1452)[3][cols - 1].color.startsWith('\x1b[38;2;'));
    assert.ok(rowsAt(2706)[2][0].color.startsWith('\x1b[38;2;'));
    assert.deepEqual(xterm256ToRgb(0), [0, 0, 0]);
    assert.deepEqual(xterm256ToRgb(15), [255, 255, 255]);
    assert.deepEqual(xterm256ToRgb(111), [135, 175, 255]);
    assert.deepEqual(xterm256ToRgb(232), [8, 8, 8]);
    assert.deepEqual(xterm256ToRgb(255), [238, 238, 238]);
  } finally { f.cleanup(); }
});

test('working comet is suppressed for error, idle, name editing, missing time and muted bubbles', async () => {
  const f = loopFixture();
  try {
    const snap = { ...(await createCompanionEngine({ paths: f.paths, language: 'en' })).tick(), isAgentWorking: true };
    const active = formatBubbleBox(snap, 20, null, 990);
    assert.ok(active.some(line => line.includes('\x1b[38;2;')));
    assert.deepEqual(active, formatBubbleBox(snap, 20, null, 1000));
    const suppressed = [
      formatBubbleBox({ ...snap, pose: 'error' }, 20, null, 990),
      formatBubbleBox({ ...snap, isAgentWorking: false }, 20, null, 990),
      formatBubbleBox(snap, 20, { active: true, draft: 'name' }, 990),
      formatBubbleBox(snap, 20, null, null),
      formatBubbleBox({ ...snap, config: { ...snap.config, showBubble: false } }, 20, null, 990),
      formatBubbleBox(snap, 5, null, 990),
      formatBubbleBox(snap, 20, null, NaN)
    ];
    for (const lines of suppressed) assert.ok(lines.every(line => !line.includes('\x1b[38;2;')));
    assert.deepEqual(formatBubbleBox(snap, 20, null, -1), formatBubbleBox(snap, 20, null, -33));
  } finally { f.cleanup(); }
});

test('bubble border palette reserves red for error and preserves precedence', () => {
  /** @type {import('../src/types.d.ts').ActionDef[]} */
  const actions = JSON.parse(readFileSync(join(PLUGIN_DIR, 'sidecars/gemini_chan/actions.json'), 'utf8'));
  assert.equal(actions.length, 37);
  for (const action of actions) {
    assert.equal(stateBorderColor(action.id, action.bubbleStyle) === '\x1b[38;5;203m', action.id === 'error', action.id);
  }
  const colors = new Map([
    ['error', 203], ['proud', 114], ['reset_hype', 114], ['done', 114], ['spin', 114],
    ['magic', 177], ['sweat', 221], ['dangling', 215], ['pout_turn', 216],
    ['petting', 212], ['coding', 81], ['holo_desk', 81], ['wrench', 81],
    ['thinking', 141], ['brainstorm', 141], ['low_quota', 214], ['quota_half', 221], ['idle', 111]
  ]);
  for (const [pose, code] of colors) assert.equal(stateBorderColor(pose, undefined), `\x1b[38;5;${code}m`, pose);
  assert.equal(stateBorderColor('new_pose', 'burst'), '\x1b[38;5;221m');
  assert.equal(stateBorderColor('new_pose', 'thought'), '\x1b[38;5;141m');
  assert.equal(stateBorderColor('error', 'love'), '\x1b[38;5;203m');
  assert.equal(stateBorderColor('magic', 'love'), '\x1b[38;5;212m');
  assert.equal(stateBorderColor('coding', 'thought'), '\x1b[38;5;81m');
  assert.equal(stateBorderColor('thinking', 'burst'), '\x1b[38;5;141m');
  assert.equal(stateBorderColor('__proto__', 'burst'), '\x1b[38;5;221m');
});

test('bubble box applies pose-specific burst colors to every border', async () => {
  const f = loopFixture();
  try {
    const snap = (await createCompanionEngine({ paths: f.paths, language: 'en' })).tick();
    for (const [pose, code] of /** @type {[string, number][]} */ ([['proud', 114], ['magic', 177], ['sweat', 221], ['pout_turn', 216], ['error', 203]])) {
      const bubble = { id: pose, text: 'Hello', style: 'burst', expiresAt: Date.now() + 1000 };
      const lines = formatBubbleBox({ ...snap, pose, bubble, config: { ...snap.config, showBubble: true } }, 40);
      assert.equal(lines.length, 4);
      for (const line of lines) {
        assert.ok(line.startsWith(`\x1b[38;5;${code}m`), pose);
        if (pose !== 'error') assert.ok(!line.includes('\x1b[38;5;203m'), pose);
      }
    }
  } finally { f.cleanup(); }
});

test('Kitty preload prefers current lookahead then caches pending frames only near the boundary', async () => {
  const f = loopFixture();
  try {
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    const snap = engine.tick();
    const kitty = createKittyRenderer({ readFile: () => Buffer.from('image') });
    const frames = Array.from({ length: 20 }, (_, i) => `current-${i}`);
    const pending = Array.from({ length: 8 }, (_, i) => `pending-${i}`);
    const view = { ...snap, framePaths: frames, frameIndex: 10, pendingPose: 'reading', pendingFramePaths: pending };
    assert.ok(preloadPoseLookahead(view, kitty));
    assert.ok(kitty.isCached('current-11'));
    assert.equal(kitty.isCached('pending-0'), false);
    for (let i = 12; i <= 16; i++) kitty.preloadFrame(`current-${i}`);
    assert.ok(preloadPoseLookahead(view, kitty));
    assert.ok(kitty.isCached('pending-0'));
    const rendered = kitty.renderFrame('pending-0', { row: 1, col: 1, cols: 40, rows: 10 });
    assert.ok(!rendered.sequence.includes('a=t'));
    const far = { ...view, frameIndex: 9 };
    for (let i = 10; i <= 15; i++) kitty.preloadFrame(`current-${i}`);
    assert.equal(preloadPoseLookahead(far, kitty), '');
    assert.equal(kitty.isCached('pending-1'), false);
    assert.ok(preloadPoseLookahead({ ...view, framePaths: [], frameIndex: 0 }, kitty));
    assert.ok(kitty.isCached('pending-1'));
    for (let i = 2; i < 6; i++) kitty.preloadFrame(`pending-${i}`);
    assert.equal(preloadPoseLookahead({ ...view, framePaths: ['single'], frameIndex: 0 }, kitty), '');
    assert.equal(kitty.isCached('pending-6'), false);
    assert.equal(preloadPoseLookahead({ ...view, framePaths: [], pendingPose: null }, kitty), '');
  } finally { f.cleanup(); }
});

test('loop-end work changes defer to boundary and coalesce to the latest phase', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t, eventId: 'coding' });
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(engine.tick(t).pose, 'coding');
    f.hook({ event: 'PreToolUse', state: 'reading', updatedAt: t + 10, eventId: 'reading' });
    const reading = engine.tick(t + 10);
    assert.equal(reading.pose, 'coding');
    assert.equal(reading.pendingPose, 'reading');
    assert.equal(reading.pendingFramePaths.length, 50);
    f.hook({ event: 'PreToolUse', state: 'searching', updatedAt: t + 20, eventId: 'searching' });
    const pending = engine.tick(t + 20);
    assert.equal(pending.pendingPose, 'searching');
    assert.ok(pending.pendingFramePaths[0].endsWith('/searching/0.png'));
    assert.equal(engine.tick(t + 4900).frameIndex, 49);
    const boundary = engine.tick(t + 5000);
    assert.equal(boundary.pose, 'searching');
    assert.equal(boundary.frameIndex, 0);
    assert.equal(boundary.pendingPose, null);
    assert.deepEqual(boundary.pendingFramePaths, []);
    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 5010, eventId: 'stop', turnId: null });
    assert.equal(engine.tick(t + 5010).pendingPose, 'idle');
    assert.equal(engine.tick(t + 9900).frameIndex, 49);
    assert.equal(engine.tick(t + 10000).pose, 'idle');
  } finally { f.cleanup(); }
});

test('manual actions preempt immediately and feed completes without an idle flash', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t, eventId: 'work' });
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(engine.tick(t).pose, 'coding');
    engine.selectPose('reading', {}, t + 10);
    assert.equal(engine.tick(t + 10).pose, 'reading');
    engine.handleAction('feed', t + 20);
    assert.equal(engine.tick(t + 20).pose, 'eat_tokens');
    assert.equal(engine.tick(t + 4920).frameIndex, 49);
    const afterFeed = engine.tick(t + 5020);
    assert.equal(afterFeed.pose, 'reading');
    assert.equal(afterFeed.frameIndex, 0);
    engine.handleAction('pin_next', t + 5030);
    const next = engine.tick(t + 5030).pose;
    assert.notEqual(next, 'reading');
    engine.handleAction('pin_prev', t + 5040);
    assert.equal(engine.tick(t + 5040).pose, 'reading');
    f.hook({ event: 'PreToolUse', state: 'wrench', updatedAt: t + 5045, eventId: 'new-work' });
    engine.handleAction('auto', t + 5050);
    assert.equal(engine.tick(t + 5050).pose, 'wrench');
    engine.handleAction('poke', t + 5060);
    assert.equal(engine.tick(t + 5060).pose, 'sweat');
    engine.handleAction('auto', t + 5070);
    assert.equal(engine.tick(t + 5070).pose, 'wrench');
  } finally { f.cleanup(); }
});

test('hook one-shot finishes its loop before switching to newly arrived work', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    f.hook({ event: 'PreToolUse', state: 'reading', updatedAt: t, eventId: 'read' });
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(engine.tick(t).pose, 'reading');
    f.hook({ event: 'Stop', state: 'done', updatedAt: t + 10, until: t + 9000, eventId: 'done', turnId: null });
    assert.equal(engine.tick(t + 10).pendingPose, 'done');
    assert.equal(engine.tick(t + 5000).pose, 'done');
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 5010, eventId: 'new-work' });
    assert.equal(engine.tick(t + 5010).pose, 'done');
    // Tick regularly so the engine does not intentionally resynchronize after a long pause.
    for (let elapsed = 500; elapsed <= 4000; elapsed += 500) assert.equal(engine.tick(t + 5000 + elapsed).pose, 'done');
    const action = engine.actions.find(item => item.id === 'done');
    const frameMs = resolveActionFrames(action, f.paths).frameMs;
    const last = engine.tick(t + 5000 + Math.ceil(frameMs * 49));
    assert.equal(last.pose, 'done');
    assert.equal(last.frameIndex, 49);
    const after = engine.tick(t + 5000 + Math.ceil(frameMs * 50));
    assert.equal(after.pose, 'coding');
    assert.equal(after.frameIndex, 0);
  } finally { f.cleanup(); }
});

test('new work discards an unstarted hook one-shot', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    f.hook({ event: 'PreToolUse', state: 'reading', updatedAt: t, eventId: 'read' });
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(engine.tick(t).pose, 'reading');
    f.hook({ event: 'Stop', state: 'done', updatedAt: t + 10, until: t + 9000, eventId: 'done', turnId: null });
    assert.equal(engine.tick(t + 10).pendingPose, 'done');
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 20, eventId: 'new' });
    assert.equal(engine.tick(t + 20).pendingPose, 'coding');
    assert.equal(engine.tick(t + 5000).pose, 'coding');
  } finally { f.cleanup(); }
});

test('short hook-error survives the boundary wait and completes exactly one loop', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t, eventId: 'work' });
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(engine.tick(t).pose, 'coding');
    f.hook({ event: 'PostToolUseFailure', state: 'error', updatedAt: t + 100, errorUntil: t + 3300, eventId: 'error' });
    assert.equal(engine.tick(t + 100).pendingPose, 'error');
    assert.equal(engine.tick(t + 4900).frameIndex, 49);
    const start = engine.tick(t + 5000);
    assert.equal(start.pose, 'error');
    assert.equal(start.frameIndex, 0);
    assert.equal(engine.tick(t + 9900).frameIndex, 49);
    const done = engine.tick(t + 10000);
    assert.notEqual(done.pose, 'error');
    assert.equal(done.frameIndex, 0);
  } finally { f.cleanup(); }
});

test('pet taps preserve the current frame until a new pout token preempts', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en', random: () => 0.9 });
    assert.equal(engine.tick(t).pose, 'idle');
    engine.handleAction('pet', t + 10);
    assert.equal(engine.tick(t + 10).pose, 'petting');
    assert.equal(engine.tick(t + 110).frameIndex, 1);
    for (let i = 0; i < 3; i++) {
      engine.handleAction('pet', t + 111 + i);
      const snap = engine.tick(t + 111 + i);
      assert.equal(snap.pose, 'petting');
      assert.equal(snap.frameIndex, 1);
    }
    engine.handleAction('pet', t + 114);
    const pout = engine.tick(t + 114);
    assert.equal(pout.pose, 'pout_turn');
    assert.equal(pout.frameIndex, 0);
  } finally { f.cleanup(); }
});

test('first tick adopts work or a persisted pin without persisting transient fields', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    f.hook({ event: 'PreToolUse', state: 'reading', updatedAt: t, eventId: 'read' });
    const work = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(work.tick(t).pose, 'reading');
    work.selectPose('coding', {}, t + 10);
    const pinned = await createCompanionEngine({ paths: f.paths, language: 'en' });
    assert.equal(pinned.tick(t + 11).pose, 'coding');
    const persisted = JSON.parse(readFileSync(f.paths.tuiConfigPath, 'utf8'));
    assert.equal(Object.hasOwn(persisted, 'pendingPose'), false);
    assert.equal(Object.hasOwn(persisted, 'pendingFramePaths'), false);
    assert.equal(Object.hasOwn(persisted, 'transitionMode'), false);
  } finally { f.cleanup(); }
});

test('picker parser handles modal keys, UTF-8 and Kitty responses', () => {
  const normal = parsePickerInput('hjkliaIA/gG \t\r\x1b\x7f\x1b[3~\x1b[127u\x1b[A').pickerEvents;
  assert.deepEqual(normal.slice(0, 4), [
    { type: 'move', dir: 'left' }, { type: 'move', dir: 'down' },
    { type: 'move', dir: 'up' }, { type: 'move', dir: 'right' }
  ]);
  assert.deepEqual(normal.slice(4, 9).map(e => e.type), Array(5).fill('enter_insert'));
  assert.deepEqual(normal.slice(9).map(e => e.type), ['jump', 'jump', 'toggle_oneshot_mode', 'toggle_oneshot_mode', 'confirm', 'escape', 'clear_query', 'delete', 'clear_query', 'move']);
  const parser = createTerminalInputParser();
  const korean = Buffer.from('한글abc');
  const events = [];
  for (const byte of korean) events.push(...parser.feedPicker(Buffer.from([byte]), 'insert').pickerEvents);
  assert.equal(events.map(e => e.type === 'insert' ? e.text : '').join(''), '한글abc');
  assert.deepEqual(parsePickerInput('\x1b[D\x7f\r\x1b', 'insert').pickerEvents.map(e => e.type), ['cursor', 'backspace', 'confirm', 'escape']);
  const mixed = parsePickerInput('\x1b_Gi=7;ENOMEM\x1b\\j', 'normal');
  assert.deepEqual(mixed.kittyErrors, [{ imageId: 7, message: 'ENOMEM' }]);
  assert.deepEqual(mixed.pickerEvents, [{ type: 'move', dir: 'down' }]);
  const split = createTerminalInputParser();
  assert.equal(split.feedPicker('\x1b[', 'normal').pickerEvents.length, 0);
  assert.deepEqual(split.feedPicker('B', 'normal').pickerEvents, [{ type: 'move', dir: 'down' }]);
});

test('pose picker filters, navigates, selects and fits small terminals', () => {
  const actions = JSON.parse(readFileSync(join(PLUGIN_DIR, 'sidecars/gemini_chan/actions.json'), 'utf8'));
  const items = buildPosePickerItems(actions, 'ko', key => translate('ko', key));
  assert.equal(items.length, 38);
  assert.equal(items.filter(item => item.oneShot).length, 12);
  assert.ok(filterPosePickerItems(items, 'wave').some(item => item.id === 'wave'));
  assert.ok(filterPosePickerItems(items, 'edge').some(item => item.id === 'edge_peek'));
  const koreanLabel = items.find(item => item.id === 'wave')?.label;
  assert.ok(koreanLabel);
  assert.ok(filterPosePickerItems(items, koreanLabel).some(item => item.id === 'wave'));
  assert.equal(filterPosePickerItems(items, '').length, 38);
  const state = createPosePickerState();
  openPosePicker(state, items);
  /** @param {import('../src/types.d.ts').PosePickerEvent} event */
  const apply = event => applyPosePickerEvent(state, event, items, 3);
  assert.equal(apply({ type: 'confirm' }).selection?.kind, 'auto');
  apply({ type: 'move', dir: 'up' });
  assert.equal(state.selectedIndex, 37);
  assert.equal(state.scrollOffset, 35);
  apply({ type: 'move', dir: 'down' });
  assert.equal(state.selectedIndex, 0);
  apply({ type: 'page', dir: 'up' });
  assert.equal(state.selectedIndex, 0);
  apply({ type: 'jump', target: 'bottom' });
  assert.equal(state.selectedIndex, 37);
  apply({ type: 'enter_insert', position: 'end' });
  apply({ type: 'insert', text: 'wave' });
  assert.equal(state.mode, 'insert');
  assert.equal(state.selectedIndex, 0);
  assert.equal(apply({ type: 'confirm' }).selection?.mode, 'once');
  apply({ type: 'toggle_oneshot_mode' });
  assert.equal(apply({ type: 'confirm' }).selection?.mode, 'loop');
  apply({ type: 'escape' });
  assert.equal(state.mode, 'normal');
  assert.equal(apply({ type: 'escape' }).result, 'close');
  openPosePicker(state, items, { pinnedId: 'idle', autoMode: false });
  assert.deepEqual(apply({ type: 'confirm' }).selection, { kind: 'pose', id: 'idle', mode: 'loop' });
  for (const [cols, rows] of [[54, 20], [24, 6], [18, 3]]) {
    const lines = formatPosePickerLines(state, items, { cols, rows, translate: key => translate('ko', key) });
    assert.equal(lines.length, rows);
    for (const line of lines) assert.ok(displayWidth(line) <= cols);
    assert.ok(!lines[0].includes('\x1b[0m─'));
  }
});

test('TUI routes a combined picker search and selection without leaking keys', async () => {
  for (const renderer of ['kitty', 'halfblock']) {
    const dir = mkdtempSync(join(tmpdir(), 'gchan-picker-tui-'));
    try {
      const child = spawn(process.execPath, ['bin/gemini-chan-tui.mjs', '--renderer', renderer, '--lang', 'en'], {
        env: { ...process.env, GEMINI_CHAN_PLUGIN_DIR: PLUGIN_DIR, GEMINI_CHAN_DATA_DIR: dir, GEMINI_CHAN_CACHE_DIR: join(dir, 'frames') }
      });
      let output = '';
      let sent = false;
      let quit = false;
      child.stdout.setEncoding('utf8');
      child.stdout.on('data', data => {
        output += data;
        if (!sent) { sent = true; child.stdin.write('miidle\r'); }
        if (!quit && output.includes('Select Pose')) { quit = true; child.stdin.write('q'); }
      });
      const timeout = setTimeout(() => child.kill(), 10000);
      const status = await new Promise(resolve => child.on('close', resolve));
      clearTimeout(timeout);
      assert.equal(status, 0);
      assert.ok(output.includes('Select Pose'));
      const config = JSON.parse(readFileSync(join(dir, 'tui-config.json'), 'utf8'));
      assert.equal(config.pinned, 'idle');
      assert.equal(config.autoMode, false);
      if (renderer === 'kitty') assert.ok(output.includes('\x1b_Ga=d,d=a,q=2\x1b\\'));
    } finally { rmSync(dir, { recursive: true, force: true }); }
  }
});

test('selectPose pins, loops and replays one cycle before restoring pinned or auto', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-picker-'));
  try {
    const paths = { ...getPaths(), pluginDir: PLUGIN_DIR, runtimeDir: dir, hookStatePath: join(dir, 'state.json'), telemetryPath: join(dir, 'telemetry.json'), tuiConfigPath: join(dir, 'config.json'), customQuotesPath: join(dir, 'quotes.json'), frameCacheDir: join(dir, 'frames') };
    const frameDir = join(paths.frameCacheDir, 'wave');
    mkdirSync(frameDir, { recursive: true });
    writeJsonAtomic(join(frameDir, '.manifest.json'), { version: 1, fps: 10, frames: ['001.png', '002.png'] });
    writeFileSync(join(frameDir, '001.png'), 'a');
    writeFileSync(join(frameDir, '002.png'), 'b');
    const engine = await createCompanionEngine({ paths });
    let now = Date.now();
    assert.equal(engine.selectPose('idle', {}, now).pinned, 'idle');
    assert.equal(engine.tick(now).pose, 'idle');
    assert.equal(engine.selectPose('wave', { mode: 'loop' }, now).pinned, 'wave');
    assert.equal(engine.tick(now + 100000).pose, 'wave');
    engine.selectPose('idle', {}, now + 100001);
    now += 100010;
    engine.selectPose('wave', { mode: 'once' }, now);
    assert.equal(engine.tick(now).frameIndex, 0);
    assert.equal(engine.tick(now + 100).frameIndex, 1);
    engine.selectPose('wave', { mode: 'once' }, now + 100);
    assert.equal(engine.tick(now + 100).frameIndex, 0);
    assert.equal(engine.tick(now + 300).pose, 'idle');
    engine.selectPose('auto', {}, now + 301);
    assert.equal(engine.config.autoMode, true);
    assert.equal(engine.config.pinned, null);
    engine.selectPose('wave', { mode: 'once' }, now + 302);
    assert.equal(engine.tick(now + 302).pose, 'wave');
    assert.notEqual(engine.tick(now + 502).pose, 'wave');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('integer scales crop source pixels and retain requested size', async () => {
  const box = { row: 1, col: 1, availCols: 12, availRows: 8, srcWidth: 256, srcHeight: 256 };
  for (const [scale, rows] of /** @type {const} */ ([['1x',6], ['2x',12], ['3x',18], ['4x',24], ['5x',30], ['6x',36]])) {
    const large = computeSpritePlacement({ ...box, availCols: 100, availRows: 50, scale });
    assert.equal(large.imgRows, rows);
    const cropped = computeSpritePlacement({ ...box, availCols: 2, availRows: 2, scale });
    assert.equal(cropped.clipped, true);
    assert.equal(cropped.imgRows, 2);
    assert.ok(Math.abs(cropped.srcH / 256 - 2 / rows) < 0.01);
    assert.equal(cropped.clamped, false);
  }
  const fixed = computeSpritePlacement({ ...box, scale: '4x' });
  assert.deepEqual(fixed, { srcCropW: 64, srcX: 96, srcY: 85, srcW: 64, srcH: 85, imgRows: 8, imgCols: 12, topRow: 1, leftCol: 1, clamped: false, clipped: true });
  const kitty = createKittyRenderer({ readFile: () => Buffer.from('image') });
  const layout = { align: /** @type {const} */ ('center'), clipRightRatio: 0, scale: /** @type {const} */ ('4x'), srcWidth: 256, srcHeight: 256 };
  assert.match(kitty.renderFrame('frame', {row:1,col:1,cols:12,rows:8}, {layout}).sequence, /,x=96,y=85,w=64,h=85,c=12,r=8/);
  const png = decodePng(readFileSync(join(PLUGIN_DIR, 'assets/states/idle_01.png')));
  assert.notDeepEqual(renderHalfblock(png,12,8,layout), renderHalfblock(png,12,8,{...layout,scale:'auto'}));
  assert.deepEqual(parseKeyInput('zZ56'), ['set_scale_5x','set_scale_6x']);
  const f = loopFixture();
  try {
    writeJsonAtomic(f.paths.tuiConfigPath, {fixedScale:true, scale:'2x'});
    const engine = await createCompanionEngine({paths:f.paths});
    assert.equal(engine.config.scale,'2x');
    engine.handleAction('toggle_bubbles');
    assert.equal(JSON.parse(readFileSync(f.paths.tuiConfigPath,'utf8')).fixedScale, true);
    const snap = engine.tick();
    const hit = computeHeaderHitRegions(snap,80).find(region => region.id === 'scale');
    assert.ok(hit);
    /** @type {import('../src/types.d.ts').MouseInputEvent} */
    const ev = {type:'mouse',button:'right',kind:'press',row:1,col:hit.startCol,shift:false,alt:false,ctrl:false};
    assert.equal(resolveMouseAction({mouseEvent:ev,layout:computeLayout(80,24),snap}),null);
    for (const flag of ['--fixed-scale','--no-fixed-scale']) assert.equal(spawnSync(process.execPath,['bin/gemini-chan-tui.mjs',flag],{encoding:'utf8'}).status,2);
  } finally { f.cleanup(); }
});

test('scale rendering keeps peek at right edge and deletes old Kitty placement before resizing', () => {
  const kitty = createKittyRenderer({ readFile: () => Buffer.from('image') });
  const png = { width: 392, height: 252, data: Buffer.alloc(392 * 252 * 4, 255) };
  const box = { row: 3, col: 5, cols: 100, rows: 40 };
  for (const scale of SCALE_MODES) {
    const layout = { ...getPoseLayout('edge_peek', { width: 392, height: 252, cropKind: 'wide' }), scale };
    const rendered = kitty.renderFrame('peek', box, { layout });
    assert.equal(rendered.leftCol + rendered.imgCols - 1, box.col + box.cols - 1);
    const lines = renderHalfblock(png, box.cols, box.rows, layout);
    for (const line of lines) assert.equal(displayWidth(line), box.cols);
    assert.match(lines[Math.floor(box.rows / 2)].replace(/\x1b\[[0-9;]*m/g, ''), /[▀▄]$/);
    if (scale !== 'auto') {
      const deletion = rendered.sequence.indexOf('a=d,d=i,i=1');
      const placement = rendered.sequence.indexOf('a=p,i=1');
      assert.ok(deletion >= 0 && deletion < placement);
    }
  }
  assert.equal(DEFAULT_MAX_IMAGES, 128);
});

test('scale input, CLI validation and localized hints', () => {
  assert.deepEqual(parseKeyInput('sS01234'), ['cycle_scale', 'cycle_scale', 'set_scale_auto', 'set_scale_1x', 'set_scale_2x', 'set_scale_3x', 'set_scale_4x']);
  assert.deepEqual(createTerminalInputParser().feedText('sS01234').textEvents, [{ type: 'insert', text: 'sS01234' }]);
  for (const lang of ['ko', 'en', 'ja', 'zh']) {
    assert.ok(displayWidth(translate(lang, 'tui.hint.narrow')) <= 40);
    assert.notEqual(translate(lang, 'tui.help.scale'), 'tui.help.scale');
  }
  for (const args of [['--scale', '1x', '--help'], ['--scale=4', '--help'], ['--scale', '5x', '--help'], ['--scale', '6x', '--help']]) {
    const result = spawnSync(process.execPath, ['bin/gemini-chan-tui.mjs', ...args], { encoding: 'utf8' });
    assert.equal(result.status, 0);
    assert.match(result.stdout, /--scale/);
  }
  const invalid = spawnSync(process.execPath, ['bin/gemini-chan-tui.mjs', '--scale', 'bad'], { encoding: 'utf8' });
  assert.equal(invalid.status, 2);
});

test('scale persists on actions but CLI overrides remain session-only, and header stays in bounds', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-scale-'));
  try {
    const paths = { ...getPaths(), pluginDir: PLUGIN_DIR, runtimeDir: dir, hookStatePath: join(dir, 'state.json'), telemetryPath: join(dir, 'telemetry.json'), tuiConfigPath: join(dir, 'tui-config.json'), customQuotesPath: join(dir, 'quotes.json'), frameCacheDir: join(dir, 'frames') };
    const engine = await createCompanionEngine({ paths });
    assert.equal(engine.config.scale, 'auto');
    for (const expected of ['1x', '2x', '3x', '4x', '5x', '6x', 'auto']) {
      engine.handleAction('cycle_scale');
      assert.equal(engine.config.scale, expected);
      assert.equal(JSON.parse(readFileSync(paths.tuiConfigPath, 'utf8')).scale, expected);
    }
    for (const scale of /** @type {const} */ (['1x', '2x', '3x', '4x', '5x', '6x', 'auto'])) {
      engine.handleAction(/** @type {import('../src/types.d.ts').TuiActionName} */ (`set_scale_${scale}`));
      assert.equal(engine.config.scale, scale);
    }
    engine.handleAction('set_scale_2x');
    const override = await createCompanionEngine({ paths, scale: '4' });
    assert.equal(override.config.scale, '4x');
    override.handleAction('toggle_bubbles');
    assert.equal(JSON.parse(readFileSync(paths.tuiConfigPath, 'utf8')).scale, '2x');
    assert.equal(override.tick().poseLayout.scale, '4x');
    override.handleAction('set_scale_1x');
    assert.equal((await createCompanionEngine({ paths })).config.scale, '1x');
    assert.equal(formatScaleBadge('auto'), '[FIT]');
    for (const scale of SCALE_MODES.slice(1)) assert.equal(formatScaleBadge(scale), `[${scale.toUpperCase()}]`);
    assert.equal(formatScaleBadge('4x'), '[4X]');
    const snap = override.tick();
    for (let cols = 1; cols <= 80; cols++) assert.ok(displayWidth(formatHeader(snap, cols, true)) <= cols);
    assert.match(formatHeader({ ...snap, config: { ...snap.config, scale: '4x' } }, 80, true), /\[4X\]/);
    assert.doesNotMatch(formatHeader(snap, 5, true), /\[1X/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('frame extraction reuses legacy caches and invalidates changed source metadata', { timeout: 120000 }, () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-cache-'));
  try {
    const pluginDir = join(dir, 'plugin');
    const cacheDir = join(dir, 'cache');
    mkdirSync(join(pluginDir, 'sidecars/gemini_chan'), { recursive: true });
    mkdirSync(join(pluginDir, 'assets/videos'), { recursive: true });
    writeFileSync(join(pluginDir, 'sidecars/gemini_chan/actions.json'), JSON.stringify([{ id: 'idle' }]));
    symlinkSync(join(PLUGIN_DIR, 'assets/videos/idle.webm'), join(pluginDir, 'assets/videos/idle.webm'));
    const options = { pluginDir, cacheDir, fps: 1, width: 56, height: 36 };
    const manifestPath = join(cacheDir, 'idle/.manifest.json');
    assert.equal(extractWebmFrames(options)[0].status, 'extracted');
    const original = JSON.parse(readFileSync(manifestPath, 'utf8'));
    assert.equal(typeof original.sourceSize, 'number');
    assert.equal(typeof original.sourceMtimeMs, 'number');
    assert.equal(extractWebmFrames(options)[0].status, 'cached');
    const { sourceSize, sourceMtimeMs, ...legacy } = original;
    writeJsonAtomic(manifestPath, legacy);
    assert.equal(extractWebmFrames(options)[0].status, 'cached');
    for (const changed of [{ sourceSize: sourceSize + 1 }, { sourceMtimeMs: sourceMtimeMs + 1 }]) {
      writeJsonAtomic(manifestPath, { ...original, ...changed });
      assert.equal(extractWebmFrames(options)[0].status, 'extracted');
      assert.deepEqual(JSON.parse(readFileSync(manifestPath, 'utf8')), original);
    }
    assert.equal(extractWebmFrames({ ...options, force: true })[0].status, 'extracted');
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('v2 extraction preserves the waving band and practically lossless wide crop, with cache compatibility', { timeout: 120000 }, () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-wide-'));
  try {
    const plugin = join(dir, 'plugin');
    const cache = join(dir, 'cache');
    const ids = ['edge_peek', 'holo_panels', 'low_quota', 'music'];
    mkdirSync(join(plugin, 'sidecars/gemini_chan'), { recursive: true });
    mkdirSync(join(plugin, 'assets/videos'), { recursive: true });
    for (const id of ids) symlinkSync(join(PLUGIN_DIR, 'assets/videos', `${id}.webm`), join(plugin, 'assets/videos', `${id}.webm`));
    const actionsPath = join(plugin, 'sidecars/gemini_chan/actions.json');
    writeFileSync(actionsPath, JSON.stringify([{ id: 'edge_peek' }]));
    extractWebmFrames({ pluginDir: plugin, cacheDir: cache, fps: 24 });
    const peek = resolveActionFrames({ id: 'edge_peek' }, { pluginDir: plugin, cacheDir: cache });
    assert.deepEqual([peek.width, peek.height, peek.cropKind], [392, 252, 'wide']);
    assert.ok(peek.paths.length >= 32);
    let maxHandBand = -1;
    for (const path of peek.paths) {
      const png = decodePng(readFileSync(path));
      assert.deepEqual([png.width, png.height], [392, 252]);
      // The raised waving hand is in y=75..99; lower rows also contain the rear body/tail.
      for (let y = 75; y < 100; y++) for (let x = 0; x < png.width; x++) {
        if (png.data[(y * png.width + x) * 4 + 3] > 20) maxHandBand = Math.max(maxHandBand, x);
      }
    }
    assert.ok(maxHandBand >= 250 && maxHandBand < Math.round(392 * 0.75), `hand band max x=${maxHandBand}`);
    writeFileSync(actionsPath, JSON.stringify(ids.slice(1).map(id => ({ id }))));
    extractWebmFrames({ pluginDir: plugin, cacheDir: cache, fps: 4 });
    for (const id of ids.slice(1)) {
      const manifest = JSON.parse(readFileSync(join(cache, id, '.manifest.json'), 'utf8'));
      assert.deepEqual([manifest.version, manifest.width, manifest.height, manifest.crop], [2, 392, 252, { x: 40, y: 0, w: 560, h: 360 }]);
      const alpha = execFileSync('ffmpeg', ['-v', 'error', '-c:v', 'libvpx-vp9', '-i', join(plugin, 'assets/videos', `${id}.webm`), '-vf', 'fps=4,alphaextract', '-f', 'rawvideo', '-pix_fmt', 'gray', 'pipe:1'], { maxBuffer: 100 * 1024 * 1024 });
      let outerMax = 0;
      let oldClipped = 0;
      for (let i = 0; i < alpha.length; i++) {
        const x = i % 640;
        if (x < 40 || x >= 600) outerMax = Math.max(outerMax, alpha[i]);
        if ((x < 120 || x >= 520) && alpha[i] > 20) oldClipped++;
      }
      // VP9 decoding leaves up to alpha=6 noise outside the planned crop in holo_panels.
      assert.ok(outerMax <= 6, `${id} outside-crop alpha=${outerMax}`);
      assert.ok(oldClipped > 0, `${id} should extend beyond the old crop`);
    }
    writeJsonAtomic(join(cache, 'edge_peek', '.manifest.json'), { version: 1, fps: 24, frames: ['001.png'] });
    const legacy = resolveActionFrames({ id: 'edge_peek' }, { pluginDir: plugin, cacheDir: cache });
    assert.deepEqual([legacy.width, legacy.height, legacy.cropKind], [256, 256, 'square']);
    const fallback = resolveActionFrames(undefined, { pluginDir: PLUGIN_DIR, cacheDir: cache });
    assert.deepEqual([fallback.width, fallback.height, fallback.cropKind], [512, 512, 'square']);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test('sprite placement fits every scale and right-aligns clipped sprites', () => {
  for (const [availCols, availRows] of [[20, 8], [40, 16], [60, 30], [100, 40]]) {
    for (const scale of SCALE_MODES) {
      for (const align of /** @type {const} */ (['center', 'right'])) {
        const box = computeSpritePlacement({ row: 3, col: 5, availCols, availRows, srcWidth: 392, srcHeight: 252, clipRightRatio: 0.25, align, scale });
        assert.ok(box.topRow >= 3 && box.topRow + box.imgRows <= 3 + availRows);
        assert.ok(box.leftCol >= 5 && box.leftCol + box.imgCols <= 5 + availCols);
        if (align === 'right') assert.equal(box.leftCol + box.imgCols, 5 + availCols);
        const target = scale === 'auto' ? availRows : Number(scale[0]) * 6;
        const expectedRows = scale === 'auto'
          ? Math.max(1, Math.min(target, availRows, Math.max(1, Math.floor(availCols / (2 * (392 / 252))))))
          : Math.min(target, availRows);
        assert.equal(box.imgRows, expectedRows);
        assert.equal(box.clamped, false);
        if (scale !== 'auto') assert.equal(box.clipped, target > availRows || Math.round(target * 2 * (294 / 252)) > availCols);
      }
    }
  }
  assert.equal(normalizeScale('4'), '4x');
  assert.equal(normalizeScale(' 2X '), '2x');
  assert.equal(normalizeScale('bad'), 'auto');
  const tiny = computeSpritePlacement({ row: 1, col: 1, availCols: 1, availRows: 2, srcWidth: 392, srcHeight: 252, align: 'right' });
  assert.equal(tiny.imgCols, 1);
  assert.equal(tiny.leftCol, 1);
});

test('png.mjs decodes bundled 512x512 RGBA sprite with transparent corner and opaque center', () => {
  const buf = readFileSync(join(PLUGIN_DIR, 'assets/states/idle_01.png'));
  const png = decodePng(buf);
  assert.equal(png.width, 512);
  assert.equal(png.height, 512);
  assert.equal(png.data.length, 512 * 512 * 4);
  // Corner (0,0) is transparent
  assert.equal(png.data[3], 0);
  // Center (256, 256) should have non-zero alpha
  const centerIdx = (256 * 512 + 256) * 4;
  assert.ok(png.data[centerIdx + 3] > 0, 'expected center pixel to be opaque');
});

test('renderHalfblock emits exact rows and visible columns with Truecolor escapes', () => {
  const buf = readFileSync(join(PLUGIN_DIR, 'assets/states/idle_01.png'));
  const png = decodePng(buf);
  const lines = renderHalfblock(png, 30, 14);
  assert.equal(lines.length, 14);
  let hasTruecolor = false;
  for (const line of lines) {
    assert.equal(displayWidth(line), 30);
    if (line.includes('\x1b[38;2;')) hasTruecolor = true;
  }
  assert.ok(hasTruecolor, 'expected 24-bit Truecolor ANSI sequence');
});

test('createKittyRenderer uploads chunked PNG once, swaps placement via d=i, and clears/frees properly', () => {
  const fakePng = Buffer.alloc(6000, 0x41);
  const kitty = createKittyRenderer({ readFile: () => fakePng });

  const first = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(first.sequence, /\x1b_Ga=t,f=100,i=1,q=1,m=1;/);
  assert.match(first.sequence, /\x1b_Gm=0;/);
  assert.match(first.sequence, /\x1b_Ga=p,i=1,p=1,c=32,r=16,C=1,q=1\x1b\\/);
  assert.equal(kitty.cachedCount, 1);

  // Re-rendering same frame at same box emits no upload and no placement spam.
  const same = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.equal(same.sequence, '');

  // forcePlace re-emits placement without re-uploading.
  const forced = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 }, { forcePlace: true });
  assert.doesNotMatch(forced.sequence, /a=t/);
  assert.match(forced.sequence, /\x1b_Ga=p,i=1,p=1,c=32,r=16,C=1,q=1\x1b\\/);

  // Switching to frame b uploads i=2 and deletes ONLY placement of i=1 (lowercase d=i).
  const second = kitty.renderFrame('/tmp/b.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(second.sequence, /\x1b_Ga=t,f=100,i=2,q=1,m=1;/);
  assert.match(second.sequence, /\x1b_Ga=p,i=2,p=1,/);
  assert.match(second.sequence, /\x1b_Ga=d,d=i,i=1,p=1,q=2\x1b\\/);
  assert.doesNotMatch(second.sequence, /d=I/);
  assert.equal(kitty.cachedCount, 2);

  // Returning to frame a reuses cached image i=1 without re-uploading a=t.
  const back = kitty.renderFrame('/tmp/a.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.doesNotMatch(back.sequence, /a=t/);
  assert.match(back.sequence, /a=p,i=1,p=1,/);
  assert.match(back.sequence, /a=d,d=i,i=2,p=1/);

  // Hide placements keeps cache; resetCache frees all terminal images with uppercase d=A.
  assert.equal(kitty.clearPlacements(), '\x1b_Ga=d,d=a,q=2\x1b\\');
  assert.equal(kitty.clearAll(), '\x1b_Ga=d,d=a,q=2\x1b\\');
  assert.equal(kitty.activeId, null);
  assert.equal(kitty.cachedCount, 2);

  assert.equal(kitty.resetCache(), '\x1b_Ga=d,d=A,q=2\x1b\\');
  assert.equal(kitty.cachedCount, 0);
});

test('createKittyRenderer protects pinned preloaded frames and evicts LRU unpinned frames with d=I', () => {
  const fakePng = Buffer.alloc(128, 0x42);
  const kitty = createKittyRenderer({ readFile: () => fakePng, maxImages: 3 });

  const pinSeq = kitty.preloadFrame('/tmp/pin.png', { pin: true });
  assert.match(pinSeq, /\x1b_Ga=t,f=100,i=1,q=1,m=0;/);
  assert.doesNotMatch(pinSeq, /a=p/);
  assert.equal(kitty.isCached('/tmp/pin.png'), true);

  // Preloading again returns empty string.
  assert.equal(kitty.preloadFrame('/tmp/pin.png', { pin: true }), '');

  kitty.renderFrame('/tmp/u1.png', { row: 6, col: 1, cols: 40, rows: 16 });
  kitty.renderFrame('/tmp/u2.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.equal(kitty.cachedCount, 3);

  // Adding a 4th frame must evict /tmp/u1.png (i=2) with uppercase d=I, keeping /tmp/pin.png (i=1).
  const fourth = kitty.renderFrame('/tmp/u3.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(fourth.sequence, /\x1b_Ga=d,d=I,i=2,q=2\x1b\\/);
  assert.equal(kitty.isCached('/tmp/pin.png'), true);
  assert.equal(kitty.isCached('/tmp/u1.png'), false);
  assert.equal(kitty.isCached('/tmp/u2.png'), true);
  assert.equal(kitty.isCached('/tmp/u3.png'), true);
});

test('resolveActionFrames supports native 24fps timing without 60ms ceiling', () => {
  const tempCache = mkdtempSync(join(tmpdir(), 'gchan-frames-'));
  try {
    const actionDir = join(tempCache, 'idle');
    writeJsonAtomic(join(actionDir, '.manifest.json'), {
      version: 1,
      fps: 24,
      size: 256,
      frames: ['001.png', '002.png']
    });
    writeFileSync(join(actionDir, '001.png'), 'a');
    writeFileSync(join(actionDir, '002.png'), 'b');

    const normal = resolveActionFrames({ id: 'idle', playbackRate: 1 }, { pluginDir: PLUGIN_DIR, cacheDir: tempCache });
    assert.equal(normal.source, 'webm-cache');
    assert.ok(normal.frameMs < 43, `expected 24fps frameMs < 43ms, got ${normal.frameMs}`);

    const fast = resolveActionFrames({ id: 'idle', playbackRate: 1.25 }, { pluginDir: PLUGIN_DIR, cacheDir: tempCache });
    assert.ok(fast.frameMs < 34, `expected 1.25x 24fps frameMs < 34ms, got ${fast.frameMs}`);
  } finally {
    rmSync(tempCache, { recursive: true, force: true });
  }
});

test('parseKeyInput maps Alt+A variants to toggle_renderer and leaves bare r/R unbound', () => {
  assert.deepEqual(parseKeyInput('\x1ba'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1bA'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[97;3u'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[65;3u'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[97;3;97u'), ['toggle_renderer']);
  assert.deepEqual(parseKeyInput('\x1b[65;11u'), ['toggle_renderer']);

  // Bare r / R must NOT trigger anything
  assert.deepEqual(parseKeyInput('r'), []);
  assert.deepEqual(parseKeyInput('R'), []);

  // Other bindings + Kitty APC ignored
  assert.deepEqual(parseKeyInput('\x1b_Gi=1;OK\x1b\\pfmalq'), [
    'pet', 'feed', 'open_pose_picker', 'auto', 'cycle_language', 'quit'
  ]);
  assert.deepEqual(parseKeyInput('mM]['), ['open_pose_picker', 'open_pose_picker', 'pin_next', 'pin_prev']);
  assert.deepEqual(parseKeyInput('\x03'), ['quit']);
});

test('statusline-bridge.mjs writes cli-telemetry.json and prints single-line ANSI status', () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-bridge-'));
  try {
    const sample = {
      conversation_id: 'conv-123',
      agent_state: 'working',
      terminal_width: 100,
      model: { id: 'gemini-4', display_name: 'Gemini 4 Neon' },
      context_window: {
        total_input_tokens: 80000,
        total_output_tokens: 20000,
        context_window_size: 500000,
        used_percentage: 20
      },
      quota: {
        'gemini-5h': { remaining_fraction: 0.85, reset_in_seconds: 3600 },
        '3p-weekly': { remaining_fraction: 0.42, reset_in_seconds: 7200 }
      }
    };

    const res = spawnSync('node', [STATUSLINE_BRIDGE], {
      input: JSON.stringify(sample),
      env: { ...process.env, GEMINI_CHAN_DATA_DIR: tempDir },
      encoding: 'utf8'
    });
    assert.equal(res.status, 0);
    const lines = res.stdout.trim().split('\n');
    assert.equal(lines.length, 1);
    assert.match(lines[0], /Gemini-chan/);
    assert.match(lines[0], /CTX 20%/);
    assert.match(lines[0], /Quota 42%/);

    const written = JSON.parse(readFileSync(join(tempDir, 'cli-telemetry.json'), 'utf8'));
    assert.equal(written.conversation_id, 'conv-123');
    assert.equal(written.quota['3p-weekly'].remaining_fraction, 0.42);

    // Malformed / empty stdin must still exit 0
    const bad = spawnSync('node', [STATUSLINE_BRIDGE], {
      input: '{not-json',
      env: { ...process.env, GEMINI_CHAN_DATA_DIR: tempDir },
      encoding: 'utf8'
    });
    assert.equal(bad.status, 0);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('createCompanionEngine handles hook poses, Alt+A toggle, pet streak, feed, language, and telemetry', async () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-state-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    const now = Date.now();
    writeFileSync(paths.hookStatePath, JSON.stringify({
      latestConversationId: 'conv-abc',
      sessions: {
        'conv-abc': {
          conversationId: 'conv-abc',
          event: 'PreToolUse',
          state: 'coding',
          tool: 'edit_file',
          updatedAt: now,
          eventId: 'evt-1',
          turnId: 'turn-1',
          turnStartedAt: now,
          turnToolCount: 1,
          turnHadError: false,
          bubbleEvents: []
        }
      }
    }));

    writeFileSync(paths.telemetryPath, JSON.stringify({
      updatedAt: now,
      conversation_id: 'conv-abc',
      model: { id: 'gemini-4', display_name: 'Gemini 4 Neon' },
      context_window: {
        used_percentage: 25,
        context_window_size: 400000,
        current_usage: { input_tokens: 75000, cache_read_input_tokens: 25000, output_tokens: 0 }
      },
      quota: {
        'gemini-5h': { remaining_fraction: 0.72, reset_in_seconds: 1800 }
      }
    }));

    const engine = await createCompanionEngine({ paths, renderer: 'kitty', language: 'en' });
    let snap = engine.tick(now);
    assert.equal(snap.pose, 'coding');
    assert.equal(snap.config.renderer, 'kitty');
    assert.ok(snap.context);
    assert.equal(snap.context.percent, 25);
    assert.equal(snap.context.cacheHitPct, 25);
    assert.ok(snap.quota.selected);
    assert.equal(snap.quota.selected.percent, 72);

    // Toggle renderer via Alt+A action
    engine.handleAction('toggle_renderer', now + 10);
    snap = engine.tick(now + 20);
    assert.equal(snap.config.renderer, 'halfblock');

    // Feed action triggers eat_tokens one-shot
    engine.handleAction('feed', now + 30);
    snap = engine.tick(now + 40);
    assert.equal(snap.pose, 'eat_tokens');

    // Cycle language en -> ja -> zh -> zh-TW -> ko
    engine.handleAction('cycle_language', now + 50);
    assert.equal(engine.config.language, 'ja');
    engine.handleAction('cycle_language', now + 60);
    assert.equal(engine.config.language, 'zh');
    engine.handleAction('cycle_language', now + 70);
    assert.equal(engine.config.language, 'zh-TW');
    engine.handleAction('cycle_language', now + 80);
    assert.equal(engine.config.language, 'ko');

    // Pet streak while idle (clear hook work first)
    writeFileSync(paths.hookStatePath, JSON.stringify({
      latestConversationId: 'conv-abc',
      sessions: {
        'conv-abc': {
          conversationId: 'conv-abc',
          event: 'Stop',
          state: 'idle',
          updatedAt: now + 7000,
          eventId: 'evt-2',
          turnId: null,
          bubbleEvents: []
        }
      }
    }));
    const idleNow = now + 10000;
    engine.tick(idleNow);
    for (let i = 0; i < 5; i++) {
      engine.handleAction('pet', idleNow + i * 100);
    }
    snap = engine.tick(idleNow + 500);
    assert.equal(snap.pose, 'pout_turn');
    assert.equal(snap.config.petCount, 4); // The fifth tap is a pout, not a pet.
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('createCompanionEngine switches work poses with 0ms dwell and preempts previous-turn one-shots', async () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-fast-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json'),
      frameCacheDir: join(tempDir, 'frames')
    };
    // Isolated per-action frame cache so the result does not depend on ~/.cache extraction state.
    /** @type {import('../src/types.d.ts').ActionDef[]} */
    const actions = JSON.parse(readFileSync(join(PLUGIN_DIR, 'sidecars/gemini_chan/actions.json'), 'utf8'));
    for (const { id } of actions) {
      const folder = join(paths.frameCacheDir, id);
      mkdirSync(folder, { recursive: true });
      const frames = Array.from({ length: 50 }, (_, i) => `${i}.png`);
      writeJsonAtomic(join(folder, '.manifest.json'), { version: 1, fps: 10, frames });
      for (const frame of frames) writeFileSync(join(folder, frame), 'frame');
    }

    /** @param {Partial<import('../src/types.d.ts').HookSessionState>} state */
    const writeHook = state => writeJsonAtomic(paths.hookStatePath, {
      latestConversationId: 'conv-fast',
      sessions: {
        'conv-fast': {
          conversationId: 'conv-fast',
          bubbleEvents: [],
          ...state
        }
      }
    });

    const t = Date.now();
    writeHook({
      event: 'PreToolUse',
      state: 'reading',
      tool: 'read_file',
      updatedAt: t,
      eventId: 'evt-1',
      turnId: 'turn-1'
    });

    const engine = await createCompanionEngine({ paths, renderer: 'kitty', language: 'en', transitionMode: 'immediate' });
    assert.equal(engine.getFirstFramePaths().length, actions.length);
    assert.equal(engine.tick(t).pose, 'reading');

    // Immediate switch to coding at t + 10 (must NOT wait 2800ms minPoseDwellMs).
    writeHook({
      event: 'PreToolUse',
      state: 'coding',
      tool: 'edit_file',
      updatedAt: t + 10,
      eventId: 'evt-2',
      turnId: 'turn-1'
    });
    assert.equal(engine.tick(t + 10).pose, 'coding');

    // Turn stops with 'done' one-shot.
    writeHook({
      event: 'Stop',
      state: 'done',
      updatedAt: t + 20,
      until: t + 6020,
      eventId: 'evt-3',
      turnId: null
    });
    assert.equal(engine.tick(t + 20).pose, 'done');

    // New turn starts immediately at t + 50 and preempts 'done' without waiting 5s.
    writeHook({
      event: 'PreToolUse',
      state: 'wrench',
      tool: 'run_command',
      updatedAt: t + 50,
      eventId: 'evt-4',
      turnId: 'turn-2'
    });
    assert.equal(engine.tick(t + 50).pose, 'wrench');

    // Second turn's Stop still plays 'done' cleanly (clips.active was cancelled on preemption).
    writeHook({
      event: 'Stop',
      state: 'done',
      updatedAt: t + 100,
      until: t + 6100,
      eventId: 'evt-5',
      turnId: null
    });
    assert.equal(engine.tick(t + 100).pose, 'done');
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('createKittyRenderer supports invalidateImageId recovery and edge_peek right-edge crop', () => {
  const fakePng = Buffer.alloc(128, 0x43);
  const kitty = createKittyRenderer({ readFile: () => fakePng });

  kitty.renderFrame('/tmp/peek.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.equal(kitty.cachedCount, 1);
  assert.equal(kitty.invalidateImageId(1), true);
  assert.equal(kitty.isCached('/tmp/peek.png'), false);

  // Next render must re-upload with a fresh image ID.
  const reuploaded = kitty.renderFrame('/tmp/peek.png', { row: 6, col: 1, cols: 40, rows: 16 });
  assert.match(reuploaded.sequence, /\x1b_Ga=t,f=100,i=2,/);

  // edge_peek alignment pushes placement flush to right column with source crop.
  const peekLayout = getPoseLayout('edge_peek');
  const peeked = kitty.renderFrame('/tmp/peek.png', { row: 6, col: 1, cols: 40, rows: 16 }, { layout: peekLayout });
  assert.equal(peeked.leftCol + peeked.imgCols - 1, 40);
  assert.match(peeked.sequence, /x=0,y=0,w=205,h=256,c=26,r=16,C=1,q=1/);
});

test('renderHalfblock clips right edge and hugs rightmost column for edge_peek', () => {
  const opaquePng = {
    width: 16,
    height: 16,
    data: Buffer.alloc(16 * 16 * 4, 255)
  };
  const lines = renderHalfblock(opaquePng, 40, 12, getPoseLayout('edge_peek'));
  assert.equal(lines.length, 12);
  for (const line of lines) {
    assert.equal(displayWidth(line), 40);
  }
  const midPlain = lines[6].replace(/\x1b\[[0-9;]*m/g, '');
  // 24-column square clipped to 80% yields 19 right-aligned columns.
  assert.equal(midPlain.slice(0, 21), ' '.repeat(21));
  assert.ok(!midPlain.slice(21).includes(' '), `expected rightmost 19 columns filled, got: ${JSON.stringify(midPlain)}`);
});

test('parseTerminalInput extracts Kitty ENOENT/ENOMEM errors with placement metadata and ignores OK', () => {
  const parsed = parseTerminalInput(
    '\x1b_Gi=7;ENOENT: image missing\x1b\\' +
    '\x1b_Gi=47,p=1;ENOENT: image not found\x1b\\' +
    '\x1b_Gp=1,i=12;ENOMEM: out of memory\x1b\\' +
    '\x1b_Gi=1,p=1;OK\x1b\\' +
    'p'
  );
  assert.deepEqual(parsed.actions, ['pet']);
  assert.deepEqual(parsed.kittyErrors, [
    { imageId: 7, message: 'ENOENT: image missing' },
    { imageId: 47, message: 'ENOENT: image not found' },
    { imageId: 12, message: 'ENOMEM: out of memory' }
  ]);
  assert.deepEqual(parseKeyInput('\x1b_Gi=47,p=1;ENOENT: image not found\x1b\\l'), ['cycle_language']);
});

test('createTerminalInputParser reassembles chunk-split Kitty APC and CSI-u sequences', () => {
  const parser = createTerminalInputParser();
  const r1 = parser.feed('p\x1b_Gi=47,p=1;');
  assert.deepEqual(r1, { actions: ['pet'], mouseEvents: [], kittyErrors: [] });
  assert.ok(parser.pendingLength > 0);

  const r2 = parser.feed('ENOENT: image not found\x1b\\\x1b[97;');
  assert.deepEqual(r2, {
    actions: [],
    mouseEvents: [],
    kittyErrors: [{ imageId: 47, message: 'ENOENT: image not found' }]
  });
  assert.ok(parser.pendingLength > 0);

  const r3 = parser.feed('3u');
  assert.deepEqual(r3, { actions: ['toggle_renderer'], mouseEvents: [], kittyErrors: [] });
  assert.equal(parser.pendingLength, 0);
});

test('createKittyRenderer defaults to safe memory cap and shrinkBudget frees cached images', () => {
  const fakePng = Buffer.alloc(128, 0x44);
  const kitty = createKittyRenderer({ readFile: () => fakePng });
  assert.equal(DEFAULT_MAX_IMAGES, 128);
  assert.equal(kitty.maxImages, 128);

  for (let i = 0; i < 80; i++) {
    kitty.renderFrame(`/tmp/f-${i}.png`, { row: 6, col: 1, cols: 40, rows: 16 });
  }
  assert.equal(kitty.cachedCount, 80);

  const custom = createKittyRenderer({ readFile: () => fakePng, maxImages: 80 });
  for (let i = 0; i < 70; i++) {
    custom.renderFrame(`/tmp/c-${i}.png`, { row: 6, col: 1, cols: 40, rows: 16 });
  }
  assert.equal(custom.cachedCount, 70);
  const freedSeq = custom.shrinkBudget();
  assert.equal(custom.maxImages, 60);
  assert.ok(custom.cachedCount < 60, `expected cachedCount < 60 after shrinkBudget, got ${custom.cachedCount}`);
  assert.match(freedSeq, /\x1b_Ga=d,d=I,i=1,q=2\x1b\\/);
});

test('computeLayout never exceeds terminal height across tiny and full panes', () => {
  for (const rows of [2, 3, 4, 7, 8, 11, 12, 17, 18, 24, 40]) {
    const layout = computeLayout(22, rows);
    assert.equal(layout.cols, 22);
    assert.equal(layout.rows, rows);
    assert.equal(layout.topUsed + layout.spriteRows + layout.bottomUsed, rows);
    assert.ok(layout.spriteRows >= 0);
  }
});

test('Korean localization has 10+ unique quotes per action, rejects terse labels, and migrates legacy en config', async () => {
  const actionsJson = JSON.parse(readFileSync(join(PLUGIN_DIR, 'sidecars/gemini_chan/actions.json'), 'utf8'));
  const koQuotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
  const terseLabels = new Set(Object.values(KO_ACTION_COPY));

  assert.ok(Array.isArray(koQuotes.ambient) && new Set(koQuotes.ambient).size >= 12);
  assert.ok(Array.isArray(koQuotes.pout?.work) && new Set(koQuotes.pout.work).size >= 6);
  assert.ok(Array.isArray(koQuotes.pout?.idle) && new Set(koQuotes.pout.idle).size >= 6);
  assert.ok(Array.isArray(koQuotes.workPoke?.default) && koQuotes.workPoke.default.length >= 4);
  assert.ok(Array.isArray(koQuotes.system?.autoResume) && koQuotes.system.autoResume.length >= 4);
  assert.ok(Array.isArray(koQuotes.system?.nameSet) && koQuotes.system.nameSet.length >= 4);
  assert.ok(Array.isArray(koQuotes.system?.nameCleared) && koQuotes.system.nameCleared.length >= 3);

  const innerW = 36;
  /**
   * @param {string} ctx
   * @param {string[]} pool
   * @param {string[]} [names]
   */
  const checkWrappedPool = (ctx, pool, names = ['', '지훈', '알렉스']) => {
    for (const raw of pool) {
      for (const name of names) {
        const formatted = formatPlayerDialogue(raw, name);
        assert.ok(formatted.length > 0, `empty formatted line in ${ctx}`);
        assert.ok(!formatted.includes('{') && !formatted.includes('}'), `unresolved placeholder in ${ctx}: ${formatted}`);
        assert.ok(!terseLabels.has(formatted), `terse label leaked in ${ctx}: ${formatted}`);
        const wrapped = wrapText(formatted, innerW, 2);
        assert.ok(wrapped.length <= 2, `too many lines in ${ctx}`);
        const totalCompact = splitGraphemes(formatted.replace(/\s+/g, '')).length;
        const consumedCompact = splitGraphemes(wrapped.join('').replace(/\s+/g, '')).length;
        assert.equal(consumedCompact, totalCompact, `unexpected truncation in ${ctx} (name=${name}): ${formatted}`);
        for (const wrappedLine of wrapped) {
          assert.ok(displayWidth(wrappedLine) <= innerW, `wrapped line overflow for ${ctx}: ${wrappedLine}`);
        }
      }
    }
  };

  for (const action of actionsJson) {
    assert.equal(typeof KO_ACTION_COPY[action.id], 'string', `missing KO label for ${action.id}`);
    const list = koQuotes.states[action.id];
    assert.ok(Array.isArray(list) && new Set(list).size >= 10, `expected >= 10 unique KO quotes for ${action.id}, got ${list?.length}`);
    checkWrappedPool(`states.${action.id}`, list);
  }
  for (const id of ['morning_stretch', 'noon_wrist_stretch', 'evening_lamp', 'bedtime_blanket', 'planet_flick', 'head_tilt_wait', 'pet_nuzzle', 'quota_half']) {
    const pool = koQuotes.states[id];
    assert.equal(pool.length, 10);
    assert.equal(pool.filter((/** @type {string} */ q) => q.includes('{?name:')).length, 5);
    checkWrappedPool(`states.${id}`, pool, ['', '지훈', '알렉스', '알렉산드리아공주']);
  }
  for (const scene of ['morning', 'late_night']) {
    const pool = koQuotes.greetings[scene];
    assert.equal(new Set(pool).size, 6);
    assert.equal(pool.filter((/** @type {string} */ q) => q.includes('{?name:')).length, 3);
    checkWrappedPool(`greetings.${scene}`, pool, ['', '지훈', '알렉스', '알렉산드리아공주']);
  }
  assert.ok(koQuotes.states.done.length >= 10);
  for (const id of ['proud', 'spin']) {
    assert.ok(new Set(koQuotes.workDone[id]).size >= 5);
    checkWrappedPool(`workDone.${id}`, koQuotes.workDone[id]);
  }
  checkWrappedPool('ambient', koQuotes.ambient);
  checkWrappedPool('pout.work', koQuotes.pout.work);
  checkWrappedPool('pout.idle', koQuotes.pout.idle);
  for (const [key, list] of Object.entries(koQuotes.workPoke)) {
    checkWrappedPool(`workPoke.${key}`, list);
  }
  checkWrappedPool('system.autoResume', koQuotes.system.autoResume);
  checkWrappedPool('system.nameCleared', koQuotes.system.nameCleared);
  checkWrappedPool('system.nameSet', koQuotes.system.nameSet, ['지훈', '알렉스']);
  checkWrappedPool('toy.feather', koQuotes.toy.feather);
  checkWrappedPool('toy.yarn', koQuotes.toy.yarn);
  checkWrappedPool('toy.selectFeather', koQuotes.toy.selectFeather);
  checkWrappedPool('toy.selectYarn', koQuotes.toy.selectYarn);
  checkWrappedPool('toy.putAway', koQuotes.toy.putAway);
  checkWrappedPool('toy.busy', koQuotes.toy.busy);
  checkWrappedPool('drag.grabbed.idle', koQuotes.drag.grabbed.idle);
  checkWrappedPool('drag.grabbed.work', koQuotes.drag.grabbed.work);
  checkWrappedPool('drag.dropped', koQuotes.drag.dropped);
  for (const [name, pool, count] of [
    ['sleep.doze', koQuotes.sleep.doze, 10], ['sleep.wake.nap', koQuotes.sleep.wake.nap, 5],
    ['sleep.wake.doze', koQuotes.sleep.wake.doze, 5], ['sleep.startledWork', koQuotes.sleep.startledWork, 10],
    ['drag.grabbed.sleeping', koQuotes.drag.grabbed.sleeping, 5], ['drag.droppedSleeping', koQuotes.drag.droppedSleeping, 5],
    ...Object.entries(koQuotes.idleByTime).map(([key, value]) => [`idleByTime.${key}`, value, ['morning', 'lunch', 'evening'].includes(key) ? 8 : 5])
  ]) {
    assert.ok(Array.isArray(pool));
    assert.equal(pool.length, count);
    assert.equal(new Set(pool).size, count);
    checkWrappedPool(String(name), pool);
  }

  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-ko-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    // Legacy config without configVersion promotes default 'en' -> 'ko' once.
    writeJsonAtomic(paths.tuiConfigPath, { renderer: 'kitty', language: 'en', petCount: 0 });
    const migrated = await createCompanionEngine({ paths });
    assert.equal(migrated.config.language, 'ko');
    assert.equal(migrated.config.configVersion, 2);
    assert.equal(migrated.tick(Date.now()).poseLabel, '대기 중');

    // Cycling once to 'en' persists configVersion: 2 and must remain 'en' on reload.
    migrated.handleAction('cycle_language', Date.now());
    assert.equal(migrated.config.language, 'en');
    const reloaded = await createCompanionEngine({ paths });
    assert.equal(reloaded.config.language, 'en');
    assert.equal(reloaded.config.configVersion, 2);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('player-name.mjs handles sanitization, batchim josa rules, and conditional templates', () => {
  assert.equal(sanitizePlayerName('\x1b[31m  지훈  \x1b[0m'), '지훈');
  assert.equal(sanitizePlayerName('a\x00b\x07c'), 'abc');
  assert.equal(sanitizePlayerName('김제미니파트너입니다요'), '김제미니파트너입'); // 16-col cap (8 Hangul chars)
  assert.equal(sanitizePlayerName('   '), '');
  assert.equal(sanitizePlayerName('김 ', { trim: false }), '김 ');

  assert.equal(hasBatchim('지훈'), true);
  assert.equal(hasBatchim('민수'), false);
  assert.equal(hasBatchim('Kevin'), true);
  assert.equal(hasBatchim('Alex'), false);
  assert.equal(hasBatchim('007'), true);
  assert.equal(hasBatchim('42'), false);

  const tpl = '{?name:{name:아/야}, }{?name:{name:은/는} |너는 }{?name:{name:이랑/랑} |같이 }코드 보자 ✨';
  assert.equal(formatPlayerDialogue(tpl, '지훈'), '지훈아, 지훈은 지훈이랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, '민수'), '민수야, 민수는 민수랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, '알렉스'), '알렉스야, 알렉스는 알렉스랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, 'Kevin'), 'Kevin아, Kevin은 Kevin이랑 코드 보자 ✨');
  assert.equal(formatPlayerDialogue(tpl, ''), '너는 같이 코드 보자 ✨');
});

test('displayWidth handles single, VS16, ZWJ emojis and narrow hints fit 40 cols', () => {
  assert.equal(displayWidth('⚡'), 2);
  assert.equal(displayWidth('☕'), 2);
  assert.equal(displayWidth('✨'), 2);
  assert.equal(displayWidth('🐾'), 2);
  assert.equal(displayWidth('❤️'), 2);
  assert.equal(displayWidth('☀️'), 2);
  assert.equal(displayWidth('🛠️'), 2);
  assert.equal(displayWidth('👩‍💻'), 2);
  assert.equal(displayWidth('✦'), 1);
  assert.equal(displayWidth('♪'), 1);
  assert.equal(displayWidth('♡'), 1);
  assert.equal(displayWidth('지훈아 ✨'), 9);
  assert.deepEqual(splitGraphemes('가❤️나'), ['가', '❤️', '나']);
  for (const lang of ['ko', 'en', 'ja', 'zh']) {
    const hint = translate(lang, 'tui.hint.narrow');
    assert.ok(displayWidth(hint) <= 40, `narrow hint exceeds 40 cols for ${lang}: ${hint} (${displayWidth(hint)})`);
  }
});

test('KO engine keeps pose bubbles alive past event expiry, rotates periodically, and persists playerName', async () => {
  const tempDir = mkdtempSync(join(tmpdir(), 'gchan-ko-name-'));
  try {
    const paths = {
      ...getPaths(),
      pluginDir: PLUGIN_DIR,
      runtimeDir: tempDir,
      hookStatePath: join(tempDir, 'state.json'),
      telemetryPath: join(tempDir, 'cli-telemetry.json'),
      tuiConfigPath: join(tempDir, 'tui-config.json'),
      customQuotesPath: join(tempDir, 'custom-quotes.json')
    };

    const t0 = 1_700_000_000_000;
    const engine = await createCompanionEngine({
      paths,
      language: 'ko',
      playerName: '지훈',
      poseBubbleRefreshMs: 5000
    });

    const firstSnap = engine.tick(t0);
    assert.ok(firstSnap.bubble?.text, 'expected initial KO pose bubble');
    assert.notEqual(firstSnap.bubble.text, firstSnap.poseLabel);
    assert.equal(firstSnap.config.playerName, '지훈');

    // Pin 'proud' -> shows pose quote (never "으쓱으쓱"), and remains expressive well past 6.2s expiry.
    engine.handleAction('pin_next', t0 + 10);
    const snapPinned = engine.tick(t0 + 20);
    assert.notEqual(snapPinned.bubble?.text, snapPinned.poseLabel);

    const afterExpiry = engine.tick(t0 + 8000);
    assert.ok(afterExpiry.bubble?.text, 'expected KO pose bubble after manual bubble expires');
    assert.notEqual(afterExpiry.bubble.text, afterExpiry.poseLabel);

    // Trigger periodic refresh on same pose.
    const refreshed = engine.tick(t0 + 14_000);
    assert.ok(refreshed.bubble?.text);
    assert.notEqual(refreshed.bubble.text, refreshed.poseLabel);

    // Resume Auto mode in KO should show persona line instead of '자동 · 에이전트 연동'.
    engine.handleAction('auto', t0 + 14_100);
    const autoSnap = engine.tick(t0 + 14_150);
    assert.notEqual(autoSnap.bubble?.text, '자동 · 에이전트 연동');

    // setPlayerName updates bubble, persists across restart, and clears on empty string.
    const setRes = engine.setPlayerName('민수', t0 + 14_200);
    assert.equal(setRes.playerName, '민수');
    const namedSnap = engine.tick(t0 + 14_250);
    assert.match(namedSnap.bubble?.text || '', /민수/);

    const reloaded = await createCompanionEngine({ paths });
    assert.equal(reloaded.config.playerName, '민수');

    const clearedEngine = await createCompanionEngine({ paths, playerName: '' });
    assert.equal(clearedEngine.config.playerName, '');

    // formatBubbleBox shows inline prompt when nameEdit is active, without changing sprite rows.
    const box = formatBubbleBox(namedSnap, 44, { active: true, draft: '지훈' });
    assert.equal(box.length, 4);
    assert.match(box[2], /> 지훈▏/);
  } finally {
    rmSync(tempDir, { recursive: true, force: true });
  }
});

test('input parser maps n to edit_name and feedText handles split Korean UTF-8 and Kitty APC', () => {
  assert.deepEqual(parseKeyInput('n'), ['edit_name']);
  assert.deepEqual(parseKeyInput('N'), ['edit_name']);

  const parser = createTerminalInputParser();
  const utf8 = Buffer.from('지훈'); // 6 bytes
  const part1 = parser.feedText(utf8.subarray(0, 2)); // incomplete 1st char
  assert.deepEqual(part1, { textEvents: [], kittyErrors: [] });

  const part2 = parser.feedText(Buffer.concat([
    utf8.subarray(2),
    Buffer.from('\x1b_Gi=12,p=1;ENOENT: image missing\x1b\\\x7f!\r')
  ]));
  assert.deepEqual(part2.kittyErrors, [{ imageId: 12, message: 'ENOENT: image missing' }]);
  assert.deepEqual(part2.textEvents, [
    { type: 'insert', text: '지훈' },
    { type: 'backspace' },
    { type: 'insert', text: '!' },
    { type: 'confirm' }
  ]);

  // Bare Escape immediately cancels in text mode.
  const esc = parser.feedText('\x1b');
  assert.deepEqual(esc, { textEvents: [{ type: 'cancel' }], kittyErrors: [] });

  // wrapPetPokes alternates multi-line KO pout & workPoke with player name formatting.
  let callCount = 0;
  const wrapped = wrapPetPokes(
    {
      resolve: () => undefined,
      reset: () => {},
      react: () => ({ id: 'pout_turn', reason: 'work' }),
      finish: () => false
    },
    {
      pout: {
        work: ['{?name:{name:아/야}, }라인 A', '{?name:{name:아/야}, }라인 B'],
        idle: ['대기 C']
      },
      workPoke: { coding: ['코딩 D'], default: ['기본 E'] }
    },
    () => '지훈',
    () => ((callCount++ % 2) * 0.1)
  );
  const firstRes = wrapped.react('coding', 1000, 'ko');
  const secondRes = wrapped.react('coding', 2000, 'ko');
  assert.ok(firstRes && typeof firstRes.text === 'string');
  assert.ok(secondRes && typeof secondRes.text === 'string');
  const first = firstRes.text;
  const second = secondRes.text;
  assert.notEqual(first, second);
  assert.match(first, /^지훈아, 라인 [AB]$/);
  assert.match(second, /^지훈아, 라인 [AB]$/);
});

test('createFastPoseScheduler matches v1.0.4 work pools, deterministic 5s rotation, and recovering mode', () => {
  const schedule = createFastPoseScheduler();
  const t = 100_000;
  assert.equal(schedule('coding', t, { work: 'coding' }), 'coding');
  assert.equal(schedule('coding', t + 4000, { work: 'coding' }), 'coding');
  assert.equal(schedule('coding', t + 5000, { work: 'coding' }), 'holo_desk');
  assert.equal(schedule('coding', t + 10_000, { work: 'coding' }), 'holo_panels');
  assert.equal(schedule('coding', t + 15_000, { work: 'coding' }), 'thinking');
  assert.equal(schedule('coding', t + 20_000, { work: 'coding' }), 'coding');

  const wrenchSchedule = createFastPoseScheduler();
  assert.equal(wrenchSchedule('wrench', t, { work: 'wrench' }), 'wrench');
  assert.equal(wrenchSchedule('wrench', t + 5000, { work: 'wrench' }), 'holo_panels');
  assert.equal(wrenchSchedule('wrench', t + 10_000, { work: 'wrench' }), 'thinking');
  assert.equal(wrenchSchedule('wrench', t + 15_000, { work: 'wrench' }), 'wrench');
  assert.equal(wrenchSchedule.peek('wrench', t + 20_000, { work: 'wrench', recovering: true }), 'sweat');
  assert.equal(wrenchSchedule('wrench', t + 20_000, { work: 'wrench', recovering: true }), 'sweat');
  assert.equal(wrenchSchedule('wrench', t + 25_000, { work: 'wrench', recovering: false }), 'wrench');
  assert.equal(wrenchSchedule('wrench', t + 30_000, { work: 'wrench', recovering: false }), 'holo_panels');
});

test('180s terminal wrench lease outlasts 90s coding lease', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en', transitionMode: 'immediate' });
    f.hook({ event: 'PreToolUse', state: 'wrench', tool: 'run_command', updatedAt: t, eventId: 'w-1', turnId: 'turn-1' });
    const activeWrench = engine.tick(t + 120_000);
    assert.equal(activeWrench.pose, 'wrench');
    assert.equal(activeWrench.isAgentWorking, true);
    const expiredWrench = engine.tick(t + 185_000);
    assert.equal(expiredWrench.isAgentWorking, false);
    assert.notEqual(expiredWrench.pose, 'wrench');

    f.hook({ event: 'PreToolUse', state: 'coding', tool: 'edit_file', updatedAt: t + 200_000, eventId: 'c-1', turnId: 'turn-2' });
    const activeCoding = engine.tick(t + 250_000);
    assert.equal(activeCoding.pose, 'coding');
    assert.equal(activeCoding.isAgentWorking, true);
    const expiredCoding = engine.tick(t + 320_000);
    assert.equal(expiredCoding.isAgentWorking, false);
    assert.notEqual(expiredCoding.pose, 'coding');
  } finally { f.cleanup(); }
});

test('post-error 5s sweat recovery returns to work in immediate and loop-end modes', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    const imm = await createCompanionEngine({ paths: f.paths, language: 'en', transitionMode: 'immediate' });
    f.hook({
      event: 'PostToolUseFailure',
      state: 'error',
      resumeState: 'coding',
      updatedAt: t,
      errorUntil: t + 3200,
      recoveryUntil: t + 8200,
      eventId: 'err-1',
      turnId: 't1'
    });
    assert.equal(imm.tick(t + 100).pose, 'error');
    assert.equal(imm.tick(t + 3500).pose, 'sweat');
    assert.equal(imm.tick(t + 8500).pose, 'coding');

    const loop = await createCompanionEngine({ paths: f.paths, language: 'en' });
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 20_000, eventId: 'work-2', turnId: 't2' });
    assert.equal(loop.tick(t + 20_000).pose, 'coding');
    f.hook({
      event: 'PostToolUseFailure',
      state: 'error',
      resumeState: 'coding',
      updatedAt: t + 24_800,
      errorUntil: t + 28_000,
      recoveryUntil: t + 33_000,
      eventId: 'err-2',
      turnId: 't2'
    });
    assert.equal(loop.tick(t + 24_800).pendingPose, 'error');
    assert.equal(loop.tick(t + 25_000).pose, 'error');
    assert.equal(loop.tick(t + 29_900).frameIndex, 49);
    assert.equal(loop.tick(t + 30_000).pose, 'sweat');
    assert.equal(loop.tick(t + 33_100).pendingPose, 'coding');
    assert.equal(loop.tick(t + 34_900).frameIndex, 49);
    assert.equal(loop.tick(t + 35_000).pose, 'coding');
  } finally { f.cleanup(); }
});

test('createTokenReward and engine eat_tokens auto-reward on >= 15,000 token delta', async () => {
  const reward = createTokenReward();
  assert.equal(reward({ turnId: 't1', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 10_000 }, state: 'coding' }), false);
  assert.equal(reward({ turnId: null, completedTurnId: 't1', conversationId: 'c1', context: { conversationId: 'other', usedTokens: 30_000 }, state: 'done' }), false);
  assert.equal(reward({ turnId: null, completedTurnId: 't1', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 24_999 }, state: 'done' }), false);
  assert.equal(reward({ turnId: null, completedTurnId: 't1', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 25_000 }, state: 'done' }), true);
  assert.equal(reward({ turnId: null, completedTurnId: 't1', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 35_000 }, state: 'done' }), false);

  assert.equal(reward({ turnId: 't2', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 10_000 }, state: 'coding' }), false);
  assert.equal(reward({ turnId: null, completedTurnId: 't2', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 30_000 }, state: 'error' }), false);
  assert.equal(reward({ turnId: 't3', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 30_000 }, state: 'coding' }), false);
  assert.equal(reward({ turnId: null, completedTurnId: 't3', conversationId: 'c1', context: { conversationId: 'c1', usedTokens: 40_000 }, state: 'done' }), false);

  const f = loopFixture();
  try {
    const t = Date.now();
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: t,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 10_000 } }
    });
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t, eventId: 'w1', turnId: 'turn-a' });
    const engine = await createCompanionEngine({ paths: f.paths, language: 'ko' });
    assert.equal(engine.tick(t).pose, 'coding');

    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: t + 4800,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 26_000 } }
    });
    f.hook({
      event: 'Stop',
      state: 'done',
      updatedAt: t + 4800,
      until: t + 20_000,
      eventId: 's1',
      turnId: null,
      completedTurnId: 'turn-a'
    });
    assert.equal(engine.tick(t + 4800).pendingPose, 'done');
    assert.equal(engine.tick(t + 5000).pose, 'done');

    const doneMs = resolveActionFrames(engine.actions.find(a => a.id === 'done'), f.paths).frameMs;
    const eatStartAt = t + 5000 + Math.ceil(doneMs * 50);
    const eatSnap = engine.tick(eatStartAt);
    assert.equal(eatSnap.pose, 'eat_tokens');
    assert.equal(eatSnap.bubble?.style, 'love');

    const eatMs = resolveActionFrames(engine.actions.find(a => a.id === 'eat_tokens'), f.paths).frameMs;
    const afterEat = engine.tick(eatStartAt + Math.ceil(eatMs * 50));
    assert.notEqual(afterEat.pose, 'eat_tokens');
    assert.equal(afterEat.isAgentWorking, false);
    assert.ok(afterEat.pose === 'idle' || afterEat.action?.idleAmbient === true);

    // New work discards unstarted token reward after Stop.
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: t + 30_000,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 30_000 } }
    });
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 30_000, eventId: 'w2', turnId: 'turn-b' });
    assert.equal(engine.tick(t + 30_000).pose, 'coding');
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: t + 34_800,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 48_000 } }
    });
    f.hook({
      event: 'Stop',
      state: 'done',
      updatedAt: t + 34_800,
      until: t + 50_000,
      eventId: 's2',
      turnId: null,
      completedTurnId: 'turn-b'
    });
    assert.equal(engine.tick(t + 35_000).pose, 'done');
    f.hook({ event: 'PreToolUse', state: 'wrench', updatedAt: t + 35_100, eventId: 'w3', turnId: 'turn-c' });
    assert.equal(engine.tick(t + 35_100).pose, 'done');
    assert.equal(engine.tick(t + 35_100 + Math.ceil(doneMs * 50)).pose, 'wrench');
  } finally { f.cleanup(); }
});

test('pinned sleeping wakes on incoming work and returns to sleeping without mutating pinned config', async () => {
  const f = loopFixture();
  try {
    const sleepingDir = join(f.paths.frameCacheDir, 'sleeping');
    mkdirSync(sleepingDir, { recursive: true });
    const sleepFrames = Array.from({ length: 50 }, (_, i) => `${i}.png`);
    writeJsonAtomic(join(sleepingDir, '.manifest.json'), { version: 1, fps: 10, frames: sleepFrames });
    for (const frame of sleepFrames) writeFileSync(join(sleepingDir, frame), 'frame');

    const t = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'en' });
    engine.selectPose('sleeping', {}, t);
    const pinnedSnap = engine.tick(t);
    assert.equal(pinnedSnap.pose, 'sleeping');
    assert.equal(pinnedSnap.config.pinned, 'sleeping');
    assert.equal(pinnedSnap.config.autoMode, false);

    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 100, eventId: 'wake-work', turnId: 'turn-w' });
    assert.equal(engine.tick(t + 100).pose, 'error');
    const wokeSnap = engine.tick(t + 5100);
    assert.equal(wokeSnap.pose, 'coding');
    assert.equal(wokeSnap.config.pinned, 'sleeping');
    assert.equal(wokeSnap.config.autoMode, false);

    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 5200, eventId: 'sleep-stop', turnId: null });
    const backToSleep = engine.tick(t + 5200);
    assert.equal(backToSleep.pose, 'sleeping');
    assert.equal(backToSleep.config.pinned, 'sleeping');
    assert.equal(backToSleep.config.autoMode, false);

    const saved = JSON.parse(readFileSync(f.paths.tuiConfigPath, 'utf8'));
    assert.equal(saved.pinned, 'sleeping');
    assert.equal(saved.autoMode, false);
  } finally { f.cleanup(); }
});

test('createQuotaPoller coalesces concurrent refreshes, retains last available quota, and expires after 20m', async () => {
  const { freshQuota } = await import(`${PLUGIN_DIR}/sidecars/gemini_chan/quota.mjs`);
  let now = 1_000_000;
  let calls = 0;
  /** @type {(v: any) => void} */
  let resolveFetch = () => {};
  /** @type {import('../src/types.d.ts').PluginQuotaData} */
  let nextPayload = {
    available: true,
    windows: {
      gemini5h: { fraction: 0.65, resetTime: new Date(now + 3600_000).toISOString() }
    }
  };
  let updates = 0;
  const poller = createQuotaPoller({
    fetchQuota: () => {
      calls += 1;
      return new Promise(resolve => { resolveFetch = resolve; });
    },
    freshQuota,
    refreshIntervalMs: 15 * 60_000,
    clock: () => now,
    enabled: false,
    onUpdate: () => { updates += 1; }
  });

  const p1 = poller.refresh();
  const p2 = poller.refresh();
  assert.equal(calls, 1);
  assert.equal(poller.isRefreshing, true);
  resolveFetch(nextPayload);
  const [r1, r2] = await Promise.all([p1, p2]);
  assert.equal(r1.quota?.available, true);
  assert.equal(r2.quota?.available, true);
  assert.equal(r1.stale, false);
  assert.equal(updates, 1);

  // Subsequent failed/unavailable fetch retains previous quota within 20m and flags stale after 15m.
  now += 16 * 60_000;
  nextPayload = { available: false, windows: {} };
  const p3 = poller.refresh();
  resolveFetch(nextPayload);
  const r3 = await p3;
  assert.equal(r3.quota?.available, true);
  assert.equal(r3.quota?.windows?.gemini5h?.fraction, 0.65);
  assert.equal(r3.stale, true);

  // Beyond 20m max age, freshQuota drops the stale quota.
  now += 5 * 60_000;
  const expired = poller.getCurrent(now);
  assert.equal(expired.quota, null);
  poller.dispose();
});

test('quota resolution prioritizes agy poller > quota-snapshot.json > cli-telemetry.json', async () => {
  const f = loopFixture();
  try {
    let t = Date.now();
    /** @type {any} */
    let fetched = {
      available: true,
      windows: {
        gemini5h: { fraction: 0.88, resetTime: new Date(t + 1800_000).toISOString() },
        claude5h: { fraction: 0.42, resetTime: new Date(t + 3600_000).toISOString() }
      }
    };
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.55, resetTime: new Date(t + 1800_000).toISOString() }
        }
      }
    });
    writeJsonAtomic(f.paths.telemetryPath, {
      updatedAt: t,
      quota: {
        'gemini-5h': { remaining_fraction: 0.31, reset_in_seconds: 900 }
      }
    });

    const engine = await createCompanionEngine({
      paths: f.paths,
      language: 'en',
      fetchQuota: async () => fetched
    });

    // Manually trigger agy refresh -> agy tier wins (42% lowest pool).
    engine.handleAction('refresh_quota', t);
    await new Promise(resolve => setTimeout(resolve, 20));
    const snapAgy = engine.tick(Date.now());
    assert.equal(snapAgy.quota.source, 'agy');
    assert.equal(snapAgy.quota.selected?.id, 'claude:5h');
    assert.equal(snapAgy.quota.selected?.percent, 42);

    // Advance past 20m so both agy poll and initial snapshot expire; refresh snapshot -> tier 2 wins.
    const tSnap = t + 21 * 60_000;
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: tSnap,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.55, resetTime: new Date(tSnap + 1800_000).toISOString() }
        }
      }
    });
    const snapFile = engine.tick(tSnap);
    assert.equal(snapFile.quota.source, 'snapshot');
    assert.equal(snapFile.quota.selected?.id, 'gemini:5h');
    assert.equal(snapFile.quota.selected?.percent, 55);

    // Advance past another 20m so snapshot expires -> falls back to telemetry tier 3.
    const tTel = tSnap + 21 * 60_000;
    const snapTel = engine.tick(tTel);
    assert.equal(snapTel.quota.source, 'telemetry');
    assert.equal(snapTel.quota.selected?.id, 'gemini:5h');
    assert.equal(snapTel.quota.selected?.percent, 31);
    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('per-pool quota reset triggers reset_hype when any pool recovers even if another stays low', async () => {
  const f = loopFixture();
  try {
    const resetHypeDir = join(f.paths.frameCacheDir, 'reset_hype');
    mkdirSync(resetHypeDir, { recursive: true });
    const frames = Array.from({ length: 10 }, (_, i) => `${i}.png`);
    writeJsonAtomic(join(resetHypeDir, '.manifest.json'), { version: 1, fps: 10, frames });
    for (const frame of frames) writeFileSync(join(resetHypeDir, frame), 'frame');

    const t = Date.now();
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.12, resetTime: new Date(t + 60_000).toISOString() },
          claude5h: { fraction: 0.10, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });

    const engine = await createCompanionEngine({
      paths: f.paths,
      transitionMode: 'immediate',
      language: 'en'
    });
    const first = engine.tick(t);
    assert.equal(first.quota.lowQuota, true);
    assert.equal(first.quota.resetTriggered, false);

    // gemini5h recovers to 100% while claude5h remains 10%.
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 1000,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 1.0, resetTime: new Date(t + 18000_000).toISOString() },
          claude5h: { fraction: 0.10, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });
    const recovered = engine.tick(t + 1000);
    assert.equal(recovered.quota.resetTriggered, true);
    assert.equal(recovered.pose, 'reset_hype');
    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('u/U cycles quota pool with persistence and g/Stop triggers refresh while r/R stay unbound', async () => {
  const f = loopFixture();
  try {
    assert.deepEqual(parseKeyInput('u'), ['cycle_quota_pool']);
    assert.deepEqual(parseKeyInput('U'), ['cycle_quota_pool']);
    assert.deepEqual(parseKeyInput('g'), ['refresh_quota']);
    assert.deepEqual(parseKeyInput('G'), ['refresh_quota']);
    assert.deepEqual(parseKeyInput('r'), []);
    assert.deepEqual(parseKeyInput('R'), []);

    const t = Date.now();
    let fetchCalls = 0;
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t,
      quota: {
        available: true,
        windows: {
          geminiWeekly: { fraction: 0.80, resetTime: new Date(t + 86400_000).toISOString() },
          claude5h: { fraction: 0.30, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });

    const engine = await createCompanionEngine({
      paths: f.paths,
      language: 'ko',
      fetchQuota: async () => {
        fetchCalls += 1;
        return { available: false, windows: {} };
      }
    });
    assert.equal(engine.tick(t).quota.selected?.id, 'claude:5h');

    // Cycle from auto (null) -> gemini:weekly
    const res1 = engine.handleAction('cycle_quota_pool', t + 10);
    assert.equal(res1.quotaSelection, 'gemini:weekly');
    assert.equal(engine.tick(t + 10).quota.selected?.id, 'gemini:weekly');

    // Reload from persisted tui-config.json preserves selection.
    const reloaded = await createCompanionEngine({ paths: f.paths, language: 'ko' });
    assert.equal(reloaded.config.quotaSelection, 'gemini:weekly');
    assert.equal(reloaded.tick(t + 20).quota.selected?.id, 'gemini:weekly');
    reloaded.dispose?.();

    // Missing saved pool falls back gracefully to lowest available pool.
    engine.handleAction('cycle_quota_pool', t + 30); // claude:5h
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 40,
      quota: {
        available: true,
        windows: {
          geminiWeekly: { fraction: 0.80, resetTime: new Date(t + 86400_000).toISOString() }
        }
      }
    });
    assert.equal(engine.tick(t + 40).quota.selected?.id, 'gemini:weekly');

    // Stop hook triggers fetchQuota once per Stop event; g action also triggers refresh.
    f.hook({ event: 'Stop', state: 'done', updatedAt: t + 50, until: t + 5000, eventId: 'stop-1' });
    engine.tick(t + 50);
    await new Promise(resolve => setTimeout(resolve, 20));
    assert.equal(fetchCalls, 1);

    engine.handleAction('refresh_quota', t + 60);
    await new Promise(resolve => setTimeout(resolve, 20));
    assert.equal(fetchCalls, 2);
    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('narrow hint width <= 40, help overlay fits rows, and quota metric line respects terminal width', () => {
  for (const lang of /** @type {const} */ (['ko', 'en', 'ja', 'zh'])) {
    assert.ok(displayWidth(translate(lang, 'tui.hint.narrow')) <= 40, `narrow hint too wide for ${lang}`);
  }
  const helpLines = formatHelpLines(40, 16, key => translate('ko', key));
  assert.equal(helpLines.length, 16);
  /** @param {string} s */
  const stripAnsi = s => s.replace(/\x1b\[[0-9;]*m/g, '');
  for (const line of helpLines) {
    assert.ok(displayWidth(stripAnsi(line)) <= 40);
  }
  assert.ok(helpLines.some(l => stripAnsi(l).includes('u / g')));
  assert.ok(helpLines.some(l => stripAnsi(l).includes('q / Ctrl+C')));

  assert.equal(quotaPoolLabel('ko', 'gemini:weekly'), 'Gemini·주간');
  const metrics = formatMetrics(/** @type {any} */ ({
    config: { language: 'ko', petCount: 3 },
    modelName: 'gemini',
    tool: null,
    context: { available: false },
    quota: {
      available: true,
      stale: true,
      selected: { id: 'gemini:weekly', percent: 72, countdown: '4시간' }
    },
    /** @param {string} key @param {Record<string, string | number>} [vars] */
    t: (key, vars) => translate('ko', key, vars)
  }), 40);
  assert.ok(displayWidth(stripAnsi(metrics[1])) <= 40);
  assert.ok(stripAnsi(metrics[1]).includes('Gemini·주간'));
  assert.ok(stripAnsi(metrics[1]).includes('~'));
});

test('PR 3: toy mode keybindings map w/W and e/E while leaving r/R unbound', () => {
  assert.deepEqual(parseKeyInput('wWeE'), ['cycle_toy', 'cycle_toy', 'play_toy', 'play_toy']);
  assert.deepEqual(parseKeyInput('rR'), []);
});

test('PR 3: toy cycling, yarn running pose, 5s loop completion, and 3200ms cooldown', async () => {
  const f = loopFixture();
  try {
    const t0 = Date.now();
    const engine1 = await createCompanionEngine({ paths: f.paths, language: 'ko', random: () => 0 });
    assert.equal(engine1.tick(t0).toy.kind, null);

    assert.equal(engine1.handleAction('cycle_toy', t0 + 10).toy, 'feather');
    assert.equal(engine1.tick(t0 + 10).toy.kind, 'feather');
    assert.equal(engine1.handleAction('cycle_toy', t0 + 20).toy, 'yarn');
    assert.equal(engine1.handleAction('cycle_toy', t0 + 30).toy, null);

    const autoFeather = engine1.handleAction('play_toy', t0 + 40);
    assert.equal(autoFeather.toy, 'feather');
    assert.ok(autoFeather.toyAction);
    assert.equal(engine1.tick(t0 + 40).toy.kind, 'feather');

    const t1 = t0 + 20_000;
    const engine2 = await createCompanionEngine({ paths: f.paths, language: 'ko', random: () => 0 });
    engine2.tick(t1);
    assert.equal(engine2.handleAction('cycle_toy', t1 + 10).toy, 'feather');
    assert.equal(engine2.handleAction('cycle_toy', t1 + 20).toy, 'yarn');

    const playYarn = engine2.handleAction('play_toy', t1 + 100);
    assert.equal(playYarn.toy, 'yarn');
    assert.equal(playYarn.toyAction, 'running');

    const activeSnap = engine2.tick(t1 + 200);
    assert.equal(activeSnap.pose, 'running');
    assert.equal(activeSnap.toy.kind, 'yarn');
    assert.equal(activeSnap.toy.playing, true);

    // 50-frame clip at 10fps completes at +5000ms (t1 + 5100) and triggers toy.finish cooldown
    const finishedSnap = engine2.tick(t1 + 5100);
    assert.equal(finishedSnap.pose, 'idle');
    assert.equal(finishedSnap.toy.kind, 'yarn');
    assert.equal(finishedSnap.toy.playing, false);
    assert.ok(finishedSnap.toy.cooldownRemainingMs > 0);

    // Within 3200ms cooldown window: play_toy stays idle and does not emit toyAction
    const duringCooldown = engine2.handleAction('play_toy', t1 + 6500);
    assert.equal(duringCooldown.toy, 'yarn');
    assert.equal(duringCooldown.toyAction, undefined);
    assert.equal(engine2.tick(t1 + 6500).pose, 'idle');

    // Past 3200ms cooldown after clip completion: yarn plays again (alternates from 'running' to 'spin')
    const afterCooldown = engine2.handleAction('play_toy', t1 + 8301);
    assert.equal(afterCooldown.toyAction, 'spin');
    assert.equal(engine2.tick(t1 + 8301).pose, 'spin');
  } finally { f.cleanup(); }
});

test('PR 3: toy busy/error protection, work/error preemption, sleeping wake, and put-away on pose commands', async () => {
  const f = loopFixture();
  try {
    const sleepingDir = join(f.paths.frameCacheDir, 'sleeping');
    mkdirSync(sleepingDir, { recursive: true });
    const sleepFrames = Array.from({ length: 50 }, (_, i) => `${i}.png`);
    writeJsonAtomic(join(sleepingDir, '.manifest.json'), { version: 1, fps: 10, frames: sleepFrames });
    for (const frame of sleepFrames) writeFileSync(join(sleepingDir, frame), 'frame');

    const t = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, language: 'ko', random: () => 0 });
    engine.handleAction('cycle_toy', t); // feather
    engine.handleAction('cycle_toy', t + 10); // yarn

    // Busy protection during active coding
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 20, eventId: 'busy-1', turnId: 'turn-1' });
    assert.equal(engine.tick(t + 20).pose, 'coding');
    const busyRes = engine.handleAction('play_toy', t + 30);
    assert.equal(busyRes.toyBusy, true);
    assert.equal(busyRes.toyAction, undefined);
    const busySnap = engine.tick(t + 30);
    assert.equal(busySnap.pose, 'coding');
    assert.ok(busySnap.bubble?.text);

    // Error protection (advance across coding 5s loop boundary)
    f.hook({ event: 'PostToolUseFailure', state: 'error', updatedAt: t + 5020, errorUntil: t + 8500, eventId: 'err-1' });
    assert.equal(engine.tick(t + 5020).pose, 'error');
    const errRes = engine.handleAction('play_toy', t + 5030);
    assert.equal(errRes.toyBusy, true);
    assert.equal(engine.tick(t + 5030).pose, 'error');

    // Return to idle (advance across error 5s loop boundary), start toy play, then preempt with work
    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 10_020, eventId: 'idle-1', turnId: null });
    assert.equal(engine.tick(t + 10_020).pose, 'idle');
    const started = engine.handleAction('play_toy', t + 10_070);
    assert.equal(started.toyAction, 'running');
    assert.equal(engine.tick(t + 10_080).pose, 'running');

    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 10_100, eventId: 'preempt-work', turnId: 'turn-2' });
    const preemptWorkSnap = engine.tick(t + 10_100);
    assert.equal(preemptWorkSnap.pendingPose, 'coding');
    assert.equal(preemptWorkSnap.toy.kind, 'yarn');
    assert.equal(preemptWorkSnap.toy.playing, false);
    assert.equal(engine.tick(t + 15_070).pose, 'coding');

    // Sleeping wake on w (cycle_toy) and e (play_toy)
    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 20_070, eventId: 'idle-3', turnId: null });
    assert.equal(engine.tick(t + 20_070).pose, 'idle');
    engine.selectPose('sleeping', {}, t + 20_100);
    assert.equal(engine.tick(t + 20_100).pose, 'sleeping');
    engine.handleAction('cycle_toy', t + 20_150); // yarn -> null while waking from sleep
    assert.equal(engine.tick(t + 20_150).pose, 'idle');

    engine.selectPose('sleeping', {}, t + 20_200);
    assert.equal(engine.tick(t + 20_200).pose, 'sleeping');
    const wakePlay = engine.handleAction('play_toy', t + 30_000);
    assert.equal(wakePlay.toy, 'feather');
    assert.ok(wakePlay.toyAction);
    assert.notEqual(engine.tick(t + 30_000).pose, 'sleeping');

    // Manual pose commands (auto, pin_next, selectPose) put away active toy
    engine.handleAction('auto', t + 30_100);
    assert.equal(engine.tick(t + 30_100).toy.kind, null);

    engine.handleAction('cycle_toy', t + 30_200);
    assert.equal(engine.tick(t + 30_200).toy.kind, 'feather');
    engine.handleAction('pin_next', t + 30_300);
    assert.equal(engine.tick(t + 30_300).toy.kind, null);

    engine.handleAction('cycle_toy', t + 30_400);
    assert.equal(engine.tick(t + 30_400).toy.kind, 'feather');
    engine.selectPose('idle', {}, t + 30_500);
    assert.equal(engine.tick(t + 30_500).toy.kind, null);

    // Immediate preemption on work and error in immediate transitionMode
    const imm = await createCompanionEngine({ paths: f.paths, language: 'ko', transitionMode: 'immediate', random: () => 0 });
    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 50_000, eventId: 'imm-idle', turnId: null });
    assert.equal(imm.tick(t + 50_000).pose, 'idle');
    imm.handleAction('cycle_toy', t + 50_010); // feather
    imm.handleAction('cycle_toy', t + 50_020); // yarn
    assert.equal(imm.handleAction('play_toy', t + 50_100).toyAction, 'running');
    assert.equal(imm.tick(t + 50_100).pose, 'running');

    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 50_200, eventId: 'imm-work', turnId: 'turn-imm' });
    const immWork = imm.tick(t + 50_200);
    assert.equal(immWork.pose, 'coding');
    assert.equal(immWork.toy.kind, 'yarn');
    assert.equal(immWork.toy.playing, false);

    f.hook({ event: 'Stop', state: 'idle', updatedAt: t + 60_000, eventId: 'imm-idle-2', turnId: null });
    assert.equal(imm.tick(t + 60_000).pose, 'idle');
    assert.ok(imm.handleAction('play_toy', t + 60_100).toyAction);
    assert.equal(imm.tick(t + 60_100).toy.playing, true);
    f.hook({ event: 'PostToolUseFailure', state: 'error', updatedAt: t + 60_200, errorUntil: t + 65_000, eventId: 'imm-err' });
    const immErr = imm.tick(t + 60_200);
    assert.equal(immErr.pose, 'error');
    assert.equal(immErr.toy.kind, 'yarn');
    assert.equal(immErr.toy.playing, false);
  } finally { f.cleanup(); }
});

test('PR 3: header toy badges, narrow hint width <= 40 across all languages, and compact help visibility', () => {
  /** @param {string} s */
  const stripAnsi = s => s.replace(/\x1b\[[0-9;]*m/g, '');
  const baseSnap = /** @type {any} */ ({
    pose: 'idle',
    config: { language: 'ko', scale: 'auto', scalePx: null, pinned: null, autoMode: true, petCount: 0 },
    modelName: 'gemini',
    toy: { kind: 'feather', playing: false, cooldownRemainingMs: 0 },
    t: (/** @type {string} */ key) => translate('ko', key)
  });

  for (let cols = 1; cols <= 80; cols++) {
    assert.ok(displayWidth(stripAnsi(formatHeader(baseSnap, cols, true))) <= cols);
  }
  assert.match(stripAnsi(formatHeader(baseSnap, 60, true)), /\[WAND\]/);
  const yarnSnap = { ...baseSnap, toy: { ...baseSnap.toy, kind: 'yarn' } };
  assert.match(stripAnsi(formatHeader(yarnSnap, 60, true)), /\[YARN\]/);

  for (const lang of /** @type {const} */ (['ko', 'en', 'ja', 'zh'])) {
    const hint = translate(lang, 'tui.hint.narrow');
    assert.ok(displayWidth(hint) <= 40, `${lang} tui.hint.narrow exceeds 40 cols: ${hint}`);
  }

  const helpLines = formatHelpLines(40, 16, key => translate('ko', key));
  assert.equal(helpLines.length, 16);
  for (const line of helpLines) {
    assert.ok(displayWidth(stripAnsi(line)) <= 40);
  }
  assert.ok(helpLines.some(l => stripAnsi(l).includes('u / g')));
  assert.ok(helpLines.some(l => stripAnsi(l).includes('w / e')));
  assert.ok(helpLines.some(l => stripAnsi(l).includes('q / Ctrl+C')));
});

test('lowQuota follows displayed quota pool, skips raw quota alert in ko, and triggers reset_hype only on actual recovery', async () => {
  const f = loopFixture();
  try {
    for (const extra of ['reset_hype', 'low_quota']) {
      const dir = join(f.paths.frameCacheDir, extra);
      mkdirSync(dir, { recursive: true });
      writeJsonAtomic(join(dir, '.manifest.json'), { version: 1, fps: 10, frames: ['0.png'] });
      writeFileSync(join(dir, '0.png'), 'frame');
    }

    const koQuotes = JSON.parse(readFileSync(new URL('../src/quotes-ko.json', import.meta.url), 'utf8'));
    const t = Date.now();

    // Telemetry quota path: selected gemini:5h (91%) must NOT trigger lowQuota even when claude:5h is 0%.
    writeJsonAtomic(f.paths.tuiConfigPath, { quotaSelection: 'gemini:5h' });
    writeJsonAtomic(f.paths.telemetryPath, {
      updatedAt: t,
      quota: {
        'gemini-5h': { remaining_fraction: 0.91, reset_in_seconds: 3600 },
        '3p-5h': { remaining_fraction: 0.0, reset_in_seconds: 3600 }
      }
    });
    const telEngine = await createCompanionEngine({
      paths: f.paths,
      transitionMode: 'immediate',
      language: 'ko'
    });
    const telHigh = telEngine.tick(t);
    assert.equal(telHigh.quota.selected?.id, 'gemini:5h');
    assert.equal(telHigh.quota.selected?.percent, 91);
    assert.equal(telHigh.quota.lowQuota, false);

    telEngine.handleAction('cycle_quota_pool', t + 100);
    const telLow = telEngine.tick(t + 100);
    assert.equal(telLow.quota.selected?.id, 'claude:5h');
    assert.equal(telLow.quota.selected?.percent, 0);
    assert.equal(telLow.quota.lowQuota, true);
    assert.equal(telLow.quota.resetTriggered, false);
    telEngine.dispose?.();

    // Snapshot quota path: test boundary rounding (24% vs 25%), cycling via u, ko quote vs raw English string, and real recovery.
    writeJsonAtomic(f.paths.tuiConfigPath, { quotaSelection: 'gemini:5h' });
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.91, resetTime: new Date(t + 3600_000).toISOString() },
          claude5h: { fraction: 0.0, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });
    const engine = await createCompanionEngine({
      paths: f.paths,
      transitionMode: 'immediate',
      language: 'ko'
    });

    const snapHigh = engine.tick(t);
    assert.equal(snapHigh.quota.selected?.id, 'gemini:5h');
    assert.equal(snapHigh.quota.lowQuota, false);
    assert.equal(snapHigh.quota.resetTriggered, false);

    // Cycle displayed pool to claude:5h (0%) -> lowQuota turns true without reset_hype; eventBubble shows KO persona low_quota line.
    engine.handleAction('cycle_quota_pool', t + 200);
    const snapLow = engine.tick(t + 35_000);
    assert.equal(snapLow.quota.selected?.id, 'claude:5h');
    assert.equal(snapLow.quota.lowQuota, true);
    assert.equal(snapLow.quota.resetTriggered, false);
    assert.notEqual(snapLow.pose, 'reset_hype');
    assert.ok(snapLow.bubble?.text);
    assert.doesNotMatch(snapLow.bubble.text, /^claude:5h:\s*0%$/);
    if (snapLow.bubble.id === 'low_quota') {
      const formattedLowQuotes = koQuotes.states.low_quota.map((/** @type {string} */ q) => formatPlayerDialogue(q, ''));
      assert.ok(formattedLowQuotes.some((/** @type {string} */ q) => snapLow.bubble?.text === `[Claude / GPT · 5h] ${q}`), `unexpected low_quota quote: ${snapLow.bubble.text}`);
    }

    // Cycle through null (auto -> lowest claude:5h) and back to gemini:5h: switching displayed pool must NOT trigger reset_hype, and clearing lowQuota removes low_quota bubble.
    engine.handleAction('cycle_quota_pool', t + 35_100);
    const snapAuto = engine.tick(t + 35_100);
    assert.equal(snapAuto.quota.resetTriggered, false);
    assert.notEqual(snapAuto.pose, 'reset_hype');

    engine.handleAction('cycle_quota_pool', t + 35_200);
    const snapBack = engine.tick(t + 35_200);
    assert.equal(snapBack.quota.selected?.id, 'gemini:5h');
    assert.equal(snapBack.quota.lowQuota, false);
    assert.equal(snapBack.quota.resetTriggered, false);
    assert.notEqual(snapBack.pose, 'reset_hype');
    assert.notEqual(snapBack.bubble?.id, 'low_quota');

    // Warning follows the actual fraction even when the displayed percentage rounds to 25%.
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 36_000,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.244, resetTime: new Date(t + 3600_000).toISOString() },
          claude5h: { fraction: 0.50, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });
    const border24 = engine.tick(t + 36_000);
    assert.equal(border24.quota.selected?.percent, 24);
    assert.equal(border24.quota.lowQuota, true);

    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 37_000,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.246, resetTime: new Date(t + 3600_000).toISOString() },
          claude5h: { fraction: 0.50, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });
    const border25 = engine.tick(t + 37_000);
    assert.equal(border25.quota.selected?.percent, 25);
    assert.equal(border25.quota.lowQuota, true);
    assert.equal(border25.quota.tier, 'low');
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 37_001,
      quota: { available: true, windows: { gemini5h: { fraction: 0.25, resetTime: null } } }
    });
    const exact25 = engine.tick(t + 37_001);
    assert.equal(exact25.quota.lowQuota, false);
    assert.equal(exact25.quota.tier, 'half');

    // Drop gemini5h below 25%, then recover to 95% -> triggers reset_hype once.
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 38_000,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.15, resetTime: new Date(t + 3600_000).toISOString() },
          claude5h: { fraction: 0.50, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });
    const dropped = engine.tick(t + 38_000);
    assert.equal(dropped.quota.lowQuota, true);
    assert.equal(dropped.quota.resetTriggered, false);

    // Real pool recovery (< 25% -> >= 90%) triggers reset_hype.
    writeJsonAtomic(f.paths.quotaSnapshotPath, {
      quotaUpdatedAt: t + 39_000,
      quota: {
        available: true,
        windows: {
          gemini5h: { fraction: 0.95, resetTime: new Date(t + 18000_000).toISOString() },
          claude5h: { fraction: 0.50, resetTime: new Date(t + 3600_000).toISOString() }
        }
      }
    });
    const recovered = engine.tick(t + 39_000);
    assert.equal(recovered.quota.resetTriggered, true);
    assert.equal(recovered.pose, 'reset_hype');
    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('ko autoMode bubbles have finite expiry, recover periodic refresh, and clear stale eventBubble across pose changes', async () => {
  const f = loopFixture();
  try {
    const t = Date.now();
    const engine = await createCompanionEngine({
      paths: f.paths,
      transitionMode: 'immediate',
      language: 'ko',
      poseBubbleRefreshMs: 5000,
      random: () => 0
    });

    /** @param {import('../src/types.d.ts').CompanionSnapshot} snap @param {string} label */
    function settleToPoseBubble(snap, label, maxSteps = 4) {
      let cur = snap;
      for (let i = 0; i < maxSteps && cur.bubble && 'expiresAt' in cur.bubble; i++) {
        assert.ok(Number.isFinite(cur.bubble.expiresAt), `${label} eventBubble expiresAt must be finite`);
        cur = engine.tick(cur.bubble.expiresAt + 10);
      }
      assert.ok(cur.bubble && 'nextRefreshAt' in cur.bubble, `${label} should restore poseBubble after expiry`);
      assert.equal(cur.bubble.id, cur.pose);
      return cur;
    }

    // Interactions must set finite expiresAt and expire cleanly back to poseBubble.
    let stepNow = t + 1000;
    for (const action of /** @type {const} */ (['pet', 'poke', 'feed'])) {
      engine.handleAction(action, stepNow);
      const during = engine.tick(stepNow + 10);
      assert.ok(during.bubble && 'expiresAt' in during.bubble, `${action} expected manualBubble`);
      assert.ok(Number.isFinite(during.bubble.expiresAt), `${action} expiresAt must be finite`);

      const expired = engine.tick(during.bubble.expiresAt + 10);
      assert.ok(
        !expired.bubble || !('expiresAt' in expired.bubble) || expired.bubble.expiresAt > during.bubble.expiresAt,
        `${action} manualBubble should expire`
      );
      settleToPoseBubble(expired, action);
      stepNow += 20_000;
    }

    // Grab release & toy play also produce finite expiry bubbles.
    engine.beginGrab(stepNow);
    engine.endGrab(stepNow + 200);
    const afterGrab = engine.tick(stepNow + 210);
    assert.ok(afterGrab.bubble && 'expiresAt' in afterGrab.bubble);
    assert.ok(Number.isFinite(afterGrab.bubble.expiresAt));
    settleToPoseBubble(engine.tick(afterGrab.bubble.expiresAt + 10), 'grab');

    stepNow += 20_000;
    engine.handleAction('cycle_toy', stepNow);
    engine.handleAction('play_toy', stepNow + 10);
    const duringToy = engine.tick(stepNow + 20);
    assert.ok(duringToy.bubble && 'expiresAt' in duringToy.bubble);
    assert.ok(Number.isFinite(duringToy.bubble.expiresAt));
    settleToPoseBubble(engine.tick(duringToy.bubble.expiresAt + 10), 'toy');

    // Work pose transitions update poseBubble cleanly and clear stale eventBubble from prior pose.
    const tWork = stepNow + 20_000;
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: tWork,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 10_000 } }
    });
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: tWork, eventId: 'w1', turnId: 'turn-w1' });
    const codingSnap = engine.tick(tWork);
    assert.equal(codingSnap.pose, 'coding');
    assert.equal(codingSnap.bubble?.id, 'coding');

    // Simulate turn completion -> Stop with >= 15k token delta -> immediate eat_tokens reward -> transition into reading work pose.
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: tWork + 1000,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 30_000 } }
    });
    f.hook({
      event: 'Stop',
      state: 'idle',
      completedTurnId: 'turn-w1',
      until: tWork + 20_000,
      updatedAt: tWork + 1000,
      eventId: 's1',
      turnId: null
    });
    const rewardSnap = engine.tick(tWork + 1000);
    assert.equal(rewardSnap.pose, 'eat_tokens');
    assert.equal(rewardSnap.bubble?.id, 'eat_tokens');
    assert.ok('expiresAt' in rewardSnap.bubble && Number.isFinite(rewardSnap.bubble.expiresAt));

    // Immediately transitioning to another work pose clears prior eventBubble so new pose quote renders.
    f.hook({ event: 'PreToolUse', state: 'reading', updatedAt: tWork + 1200, eventId: 'w2', turnId: 'turn-w2' });
    const readingSnap = engine.tick(tWork + 1200);
    assert.equal(readingSnap.pose, 'reading');
    assert.equal(readingSnap.bubble?.id, 'reading');

    // Idle pose periodic refresh updates nextRefreshAt once poseBubbleRefreshMs elapses.
    f.hook({ event: 'Stop', state: 'idle', updatedAt: tWork + 2000, eventId: 's2', turnId: null });
    const idle1 = engine.tick(tWork + 2000);
    assert.equal(idle1.pose, 'idle');
    assert.equal(idle1.bubble?.id, 'idle');
    const prevNextRefresh = 'nextRefreshAt' in idle1.bubble ? idle1.bubble.nextRefreshAt : 0;
    const idle2 = engine.tick(prevNextRefresh + 10);
    assert.ok(idle2.bubble && 'nextRefreshAt' in idle2.bubble);
    assert.ok(idle2.bubble.nextRefreshAt > prevNextRefresh);

    // Loop-end mode also clears stale eventBubble when advancing to a new work pose.
    const loopEngine = await createCompanionEngine({
      paths: f.paths,
      transitionMode: 'loop-end',
      language: 'ko',
      poseBubbleRefreshMs: 5000,
      random: () => 0
    });
    const tLoop = tWork + 30_000;
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: tLoop,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 35_000 } }
    });
    f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: tLoop, eventId: 'lw1', turnId: 'turn-lw1' });
    assert.equal(loopEngine.tick(tLoop).pose, 'coding');
    writeJsonAtomic(f.paths.telemetryPath, {
      conversation_id: 'conv',
      updatedAt: tLoop + 4800,
      context_window: { context_window_size: 200_000, current_usage: { input_tokens: 55_000 } }
    });
    f.hook({
      event: 'Stop',
      state: 'idle',
      completedTurnId: 'turn-lw1',
      until: tLoop + 25_000,
      updatedAt: tLoop + 4800,
      eventId: 'ls1',
      turnId: null
    });
    assert.equal(loopEngine.tick(tLoop + 4800).pendingPose, 'eat_tokens');
    const loopEat = loopEngine.tick(tLoop + 5000);
    assert.equal(loopEat.pose, 'eat_tokens');
    assert.equal(loopEat.bubble?.id, 'eat_tokens');

    f.hook({ event: 'PreToolUse', state: 'wrench', updatedAt: tLoop + 5100, eventId: 'lw2', turnId: 'turn-lw2' });
    assert.equal(loopEngine.tick(tLoop + 5100).pendingPose, 'wrench');
    const eatMs = resolveActionFrames(loopEngine.actions.find(a => a.id === 'eat_tokens'), f.paths).frameMs;
    const loopWrench = loopEngine.tick(tLoop + 5000 + Math.ceil(eatMs * 50));
    assert.equal(loopWrench.pose, 'wrench');
    assert.equal(loopWrench.bubble?.id, 'wrench');
    loopEngine.dispose?.();

    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('createBubbleDebugLogger writes deduplicated JSONL on transitions and respects cap and enabled flag', () => {
  const dir = mkdtempSync(join(tmpdir(), 'gchan-bdbg-'));
  try {
    const disabledPath = join(dir, 'disabled.log');
    const disabled = createBubbleDebugLogger({ filePath: disabledPath, enabled: false });
    const baseSnap = /** @type {any} */ ({
      pose: 'idle',
      bubble: { id: 'idle', text: '대기 중', style: 'speech', updatedAt: 100, nextRefreshAt: 5000 },
      quota: { selected: { id: 'gemini:5h', percent: 91 }, lowQuota: false, resetTriggered: false },
      isAgentWorking: false,
      config: { autoMode: true }
    });
    disabled.log(baseSnap);
    assert.equal(existsSync(disabledPath), false);

    const logPath = join(dir, 'bubble-debug.log');
    const logger = createBubbleDebugLogger({ filePath: logPath, enabled: true, maxBytes: 420 });
    logger.log(baseSnap);
    logger.log(baseSnap); // Duplicate signature skipped
    assert.equal(readFileSync(logPath, 'utf8').trim().split('\n').length, 1);

    logger.log({
      ...baseSnap,
      pose: 'coding',
      bubble: { id: 'coding', text: '코딩 중', style: 'speech', updatedAt: 200, nextRefreshAt: 5200 },
      isAgentWorking: true
    });
    const lines = readFileSync(logPath, 'utf8').trim().split('\n').map(l => JSON.parse(l));
    assert.equal(lines.length, 2);
    assert.equal(lines[0].pose, 'idle');
    assert.equal(lines[1].pose, 'coding');
    assert.equal(lines[1].bubbleText, '코딩 중');

    // Further writes beyond maxBytes cap are ignored cleanly.
    for (let i = 0; i < 10; i++) {
      logger.log({
        ...baseSnap,
        pose: `pose-${i}`,
        bubble: { id: `pose-${i}`, text: 'x'.repeat(120), style: 'speech', expiresAt: 1000 + i }
      });
    }
    const finalSize = readFileSync(logPath, 'utf8').length;
    assert.ok(finalSize < 850);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
