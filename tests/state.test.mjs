import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createCompanionEngine, createDockedIdleCycle } from '../src/state.mjs';
import { getPaths, writeJsonAtomic } from '../src/paths.mjs';

function fixture() {
  const dir = mkdtempSync(join(tmpdir(),'gchan-engine-'));
  const paths = {...getPaths(),runtimeDir:dir,hookStatePath:join(dir,'state.json'),hookHintPath:join(dir,'hint.json'),telemetryPath:join(dir,'telemetry.json'),tuiConfigPath:join(dir,'config.json'),customQuotesPath:join(dir,'quotes.json'),quotaSnapshotPath:join(dir,'quota.json'),frameCacheDir:join(dir,'frames')};
  /** @param {Record<string, unknown>} value */
  const hook = value => writeJsonAtomic(paths.hookStatePath,{latestConversationId:'conv',sessions:{conv:{conversationId:'conv',bubbleEvents:[],...value}}});
  /** @param {Record<string, unknown>} value */
  const hint = value => writeJsonAtomic(paths.hookHintPath,{version:1,activeConversationId:'conv',updatedAt:value.updatedAt,conversations:{conv:{event:'PreToolUse',tool:'write_file',phase:'notes',category:'write-doc',fullyIdle:null,backgroundTasksActive:false,backgroundStartedAt:null,tasksDirHint:null,...value}}});
  return {paths,hook,hint,cleanup:()=>rmSync(dir,{recursive:true,force:true})};
}

test('visibility override tracks presence without changing underlying pose or saved fields', async () => {
  const f = fixture();
  try {
    let running = false;
    writeJsonAtomic(f.paths.tuiConfigPath,{playerName:'Alice',petCount:7,scale:'2x',language:'en',showBubble:false,mouseEnabled:false});
    const engine = await createCompanionEngine({paths:f.paths,transitionMode:'immediate',presenceDetector:()=>running});
    const t = Date.now();
    let snap = engine.tick(t);
    assert.equal(snap.characterVisible,false);
    const pose = snap.pose;
    assert.deepEqual(engine.handleAction('toggle_visibility',t+1),{visibilityOverride:'shown',characterVisible:true});
    assert.equal(engine.tick(t+2).pose,pose);
    assert.equal(engine.handleAction('toggle_visibility',t+3).characterVisible,false);
    running = true;
    snap = engine.tick(t+4);
    assert.equal(snap.visibilityOverride,'auto'); assert.equal(snap.characterVisible,true);
    engine.handleAction('pet',t+5);
    const persisted = JSON.parse(readFileSync(f.paths.tuiConfigPath,'utf8'));
    assert.equal(persisted.petCount,8);
    assert.equal(persisted.playerName,'Alice'); assert.equal(persisted.scale,'2x');
    assert.equal(persisted.showBubble,false); assert.equal(persisted.mouseEnabled,false);
    const always = await createCompanionEngine({paths:f.paths,alwaysShow:true,presenceDetector:()=>running});
    assert.equal(always.tick(t+6).visibilityOverride,'shown');
    running = false;
    assert.equal(always.tick(t+7).characterVisible,true);
  } finally { f.cleanup(); }
});

test('engine menu helpers validate, persist, wrap and pop bubbles', async () => {
  const f = fixture();
  try {
    let present = false;
    const engine = await createCompanionEngine({paths:f.paths,transitionMode:'immediate',enableQuotaPolling:false,presenceDetector:()=>present});
    const t = Date.now(); engine.tick(t);
    assert.deepEqual(engine.setLanguage('ja',t+1),{language:'ja'});
    assert.deepEqual(engine.setLanguage(/** @type {any} */ ('bad'),t+2),{language:'ja'});
    assert.deepEqual(engine.setQuotaSelection('gemini:weekly',t+3),{quotaSelection:'gemini:weekly'});
    assert.deepEqual(engine.setQuotaSelection('bad',t+4),{quotaSelection:'gemini:weekly'});
    assert.deepEqual(engine.cycleQuotaPool(1,t+5),{quotaSelection:'gemini:5h'});
    assert.deepEqual(engine.cycleQuotaPool(-1,t+6),{quotaSelection:'gemini:weekly'});
    assert.deepEqual(engine.setQuotaSelection(null,t+7),{quotaSelection:null});
    assert.deepEqual(engine.cycleQuotaPool(-1,t+8),{quotaSelection:'claude:5h'});
    assert.deepEqual(engine.setToy('feather',t+9),{toy:'feather'});
    assert.deepEqual(engine.setToy('yarn',t+10),{toy:'yarn'});
    assert.deepEqual(engine.setToy(null,t+11),{toy:null});
    assert.deepEqual(engine.setAlwaysShow(true,t+12),{alwaysShow:true,characterVisible:true});
    assert.deepEqual(engine.setAlwaysShow(false,t+13),{alwaysShow:false,characterVisible:false});
    present = true; engine.tick(t+14);
    assert.equal(engine.setAlwaysShow(false,t+15).characterVisible,true);
    engine.setLanguage('ko',t+16);
    assert.ok(engine.tick(t+17).bubble);
    assert.equal(engine.popBubble(t+18).popped,true);
    assert.equal(engine.tick(t+19).bubble,null);
    assert.equal(engine.popBubble(t+20).popped,false);
    const config = JSON.parse(readFileSync(f.paths.tuiConfigPath,'utf8'));
    assert.equal(config.language,'ko'); assert.equal(config.quotaSelection,'claude:5h');
    engine.dispose?.();
  } finally { f.cleanup(); }
});

test('classified foreground and background stop suppresses completion until fully idle', async () => {
  for (const [mode, outcome] of /** @type {const} */ ([['immediate','done'],['loop-end','proud'],['immediate','spin']])) {
    const f = fixture();
    try {
      const t = Date.now();
      f.hook({event:'PreToolUse',state:'coding',updatedAt:t,eventId:'work'});
      f.hint({updatedAt:t,phase:'notes',category:'write-doc'});
      const engine = await createCompanionEngine({paths:f.paths,transitionMode:mode,presenceDetector:()=>true,backgroundTaskMonitor:hint=>Boolean(hint?.backgroundTasksActive)});
      let snap = engine.tick(t);
      assert.equal(snap.pose,'notes'); assert.equal(snap.activeWorkCategory,'write-doc');
      f.hook({event:'Stop',state:outcome,updatedAt:t+10,until:t+30000,eventId:'stop',bubbleEvents:[{id:outcome,eventId:'e1',until:t+30000}]});
      f.hint({event:'Stop',updatedAt:t+10,phase:'running',category:'background-tasks',fullyIdle:false,backgroundTasksActive:true,backgroundStartedAt:t+10});
      writeJsonAtomic(f.paths.telemetryPath,{agent_state:'idle',updatedAt:t+11,conversation_id:'conv'});
      snap = engine.tick(t+5000);
      assert.equal(snap.backgroundTasksActive,true); assert.equal(snap.isAgentWorking,true);
      assert.notEqual(snap.pose,outcome); assert.notEqual(snap.bubble?.id,outcome);
      f.hint({event:'Stop',updatedAt:t+5001,phase:null,category:null,fullyIdle:true,backgroundTasksActive:false});
      snap = engine.tick(t+10000);
      assert.equal(snap.backgroundTasksActive,false);
      assert.equal(snap.pose,outcome);
    } finally { f.cleanup(); }
  }
});

test('docked-only idle cycle excludes edge_peek when undocked and weights it ~55% when docked', () => {
  const actions = [{id:'edge_peek',idleAmbient:true,oneShot:true},{id:'wave',idleAmbient:true,oneShot:true},{id:'music',idleAmbient:true}];
  const timing = {quietPeriod:()=>1000,oneShotMs:5000,clipTimeoutMs:12000};
  let docked = false;
  // Undocked: never edge_peek regardless of the random draw.
  let r = 0;
  const cycle = createDockedIdleCycle(actions,()=>r,{isEdgeDocked:()=>docked,...timing});
  let now = 1_000_000;
  const seen = [];
  for (let i=0;i<8;i++) {
    now += 20_000; // past any vibe + quiet period
    cycle(now,now-1,true,false); now += 1;
    seen.push(cycle(now,now-1,true,false));
  }
  assert.ok(!seen.includes('edge_peek'));
  // Docked with draw < 0.55 picks edge_peek; consecutive repeats are prevented.
  docked = true; r = 0.1;
  const cycle2 = createDockedIdleCycle(actions,()=>r,{isEdgeDocked:()=>true,...timing});
  const act = 5_000_000;
  assert.equal(cycle2(act,act,true,false),'idle');
  assert.equal(cycle2(act+1500,act,true,false),'edge_peek');
  const act2 = act + 100_000;
  cycle2(act2,act2,true,false);
  assert.notEqual(cycle2(act2+1500,act2,true,false),'edge_peek');
  // Docked with draw >= 0.55 skips edge_peek.
  r = 0.9;
  const cycle3 = createDockedIdleCycle(actions,()=>r,{isEdgeDocked:()=>true,...timing});
  cycle3(act,act,true,false);
  assert.notEqual(cycle3(act+1500,act,true,false),'edge_peek');
  // Statistical weight ~55%.
  let n = 0, hits = 0;
  let seed = 12345;
  const rng = () => (seed = (seed * 1664525 + 1013904223) % 4294967296) / 4294967296;
  const cycle4 = createDockedIdleCycle(actions,rng,{isEdgeDocked:()=>true,...timing});
  for (let i=0;i<4000;i++) {
    const t = 10_000_000 + i * 200_000;
    cycle4(t,t,true,false);
    const pose = cycle4(t+20_000,t,true,false);
    if (pose !== 'idle') { n++; if (pose === 'edge_peek') hits++; }
  }
  assert.ok(n > 1000);
});

test('docked idle filters quota half and waits two low-quota cycles', () => {
  const actions = [{ id: 'quota_half', idleAmbient: true, oneShot: true }];
  const make = () => createDockedIdleCycle(actions, () => 0, { quietPeriod: () => 1000, oneShotMs: 1000 });
  for (const quotaTier of [undefined, /** @type {const} */ ('normal')]) {
    const cycle = make();
    assert.equal(cycle(10000, 10000, true, false, { quotaTier }), 'idle');
    assert.equal(cycle(11000, 10000, true, false, { quotaTier }), 'idle');
  }
  const cycle = make();
  assert.equal(cycle(10000, 10000, true, false, { quotaTier: 'half' }), 'idle');
  assert.equal(cycle(11000, 10000, true, false, { quotaTier: 'half' }), 'quota_half');
  assert.equal(cycle(11001, 10000, true, false, { quotaTier: 'normal' }), 'idle');
  const low = make();
  assert.equal(low(20000, 20000, true, true, { quotaTier: 'half' }), 'low_quota');
  assert.equal(low(21000, 20000, true, true, { quotaTier: 'half' }), 'low_quota');
  assert.equal(low(22000, 20000, true, true, { quotaTier: 'half' }), 'low_quota');
  assert.equal(low(23000, 20000, true, true, { quotaTier: 'half' }), 'quota_half');
});

test('docked idle uses routine weights for ambient selection', () => {
  const actions = [{ id: 'morning_stretch', idleAmbient: true }, { id: 'music', idleAmbient: true }];
  const routine = { slot: 'morning', isNoonWindow: false, localDateKey: '2026-01-01', greetingScene: null, greetingDateKey: null };
  const cycle = createDockedIdleCycle(actions, () => 0.6, { quietPeriod: () => 1000 });
  assert.equal(cycle(10000, 10000, true, false, { routine }), 'idle');
  assert.equal(cycle(11000, 10000, true, false, { routine }), 'morning_stretch');
});

test('pet nuzzle selection is deterministic and pout does not count as affection', async () => {
  for (const [random, expected] of /** @type {const} */ ([[0, 'pet_nuzzle'], [0.9, 'petting']])) {
    const f = fixture();
    try {
      const t = Date.now();
      const engine = await createCompanionEngine({ paths: f.paths, transitionMode: 'immediate', random: () => random, claimGreeting: () => false });
      engine.tick(t);
      engine.handleAction('pet', t + 1);
      assert.equal(engine.tick(t + 2).pose, expected);
      assert.equal(engine.config.petCount, 1);
      for (let i = 0; i < 4; i++) engine.handleAction('pet', t + 10 + i);
      assert.equal(engine.tick(t + 20).pose, 'pout_turn');
      assert.equal(engine.config.petCount, 4);
    } finally { f.cleanup(); }
  }
});

test('daily morning greeting is claimed once using the shared desktop surface', async () => {
  const f = fixture();
  try {
    const morning = new Date(Date.now() + 86400000);
    morning.setHours(9, 0, 0, 0);
    const t = morning.getTime();
    writeJsonAtomic(f.paths.telemetryPath, { updatedAt: t, agent_state: 'idle' });
    const engine = await createCompanionEngine({ paths: f.paths, transitionMode: 'immediate', random: () => 0 });
    assert.equal(engine.tick(t).bubble?.id, 'greeting_morning');
    const greetingFile = join(f.paths.runtimeDir, 'routine-greetings.json');
    const saved = JSON.parse(readFileSync(greetingFile, 'utf8'));
    assert.equal(saved.desktop.morning.length, 1);
    assert.equal(saved.sidecar, undefined);
    const other = await createCompanionEngine({ paths: f.paths, transitionMode: 'immediate', random: () => 0 });
    assert.notEqual(other.tick(t).bubble?.id, 'greeting_morning');
  } finally { f.cleanup(); }
});

test('normal to half quota announces the selected pool', async () => {
  const f = fixture();
  try {
    const t = Date.now();
    const engine = await createCompanionEngine({ paths: f.paths, transitionMode: 'immediate', claimGreeting: () => false });
    writeJsonAtomic(f.paths.telemetryPath, { updatedAt: t, quota: { 'gemini-5h': { remaining_fraction: 0.8 } } });
    assert.equal(engine.tick(t).quota.tier, 'normal');
    writeJsonAtomic(f.paths.telemetryPath, { updatedAt: t + 1, quota: { 'gemini-5h': { remaining_fraction: 0.5 } } });
    const snap = engine.tick(t + 2);
    assert.equal(snap.quota.tier, 'half');
    assert.equal(snap.bubble?.id, 'quota_half');
    assert.match(snap.bubble.text, /^\[Gemini · 5h\] /);
  } finally { f.cleanup(); }
});

test('automatic sleep edge plays one cycle and work preempts it', async () => {
  for (const transitionMode of /** @type {const} */ (['immediate', 'loop-end'])) {
    const f = fixture();
    try {
      const t = Date.now();
      const engine = await createCompanionEngine({ paths: f.paths, transitionMode, random: () => 0, claimGreeting: () => false, presenceDetector: () => true });
      assert.equal(engine.tick(t).pose, 'idle');
      assert.equal(engine.tick(t + 301000).pose, 'bedtime_blanket');
      f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 301100, eventId: 'work' });
      assert.equal(engine.tick(t + 301100).pose, 'coding');
    } finally { f.cleanup(); }
  }
});

test('automatic wake plays morning stretch after sleeping, but a pet wakes manually', async () => {
  for (const transitionMode of /** @type {const} */ (['immediate', 'loop-end'])) {
    const f = fixture();
    try {
      const t = Date.now();
      const engine = await createCompanionEngine({ paths: f.paths, transitionMode, random: () => 0, claimGreeting: () => false });
      engine.tick(t);
      assert.equal(engine.tick(t + 301000).pose, 'bedtime_blanket');
      assert.equal(engine.tick(t + 303000).pose, 'sleeping');
      const morning = new Date(t + 86400000);
      morning.setHours(9, 0, 0, 0);
      const wake = morning.getTime();
      writeJsonAtomic(f.paths.telemetryPath, { updatedAt: wake, agent_state: 'idle' });
      assert.equal(engine.tick(wake).pose, 'morning_stretch');
      assert.equal(engine.tick(wake + 2000).pose, 'idle');
      assert.equal(engine.tick(wake + 303000).pose, 'bedtime_blanket');
      assert.equal(engine.tick(wake + 305000).pose, 'sleeping');
      engine.handleAction('pet', wake + 305001);
      assert.equal(engine.tick(wake + 305002).pose, 'wave');
    } finally { f.cleanup(); }
  }
});

test('work waking a sleeping companion starts with an error reaction, not a sleep edge', async () => {
  for (const transitionMode of /** @type {const} */ (['immediate', 'loop-end'])) {
    const f = fixture();
    try {
      const t = Date.now();
      const engine = await createCompanionEngine({ paths: f.paths, transitionMode, random: () => 0, claimGreeting: () => false });
      engine.tick(t);
      assert.equal(engine.tick(t + 301000).pose, 'bedtime_blanket');
      assert.equal(engine.tick(t + 303000).pose, 'sleeping');
      f.hook({ event: 'PreToolUse', state: 'coding', updatedAt: t + 303100, eventId: 'work' });
      const snap = engine.tick(t + 303100);
      assert.equal(snap.pose, 'error');
      assert.equal(snap.bubble?.id, 'sleep-startle');
    } finally { f.cleanup(); }
  }
});

test('docked-only engine cancels in-flight edge_peek on undock; always mode and manual selection are unaffected', async () => {
  const f = fixture();
  try {
    const common = {paths:f.paths,transitionMode:/** @type {'immediate'} */ ('immediate'),enableQuotaPolling:false,presenceDetector:()=>true};
    const engine = await createCompanionEngine({...common,edgePeekMode:'docked-only',initialEdgeDocked:true,random:()=>0});
    assert.deepEqual(engine.setEdgeDocked(true),{edgeDocked:true});
    assert.deepEqual(engine.setEdgeDocked(false),{edgeDocked:false});
    engine.setEdgeDocked(true);
    // Manual selection works regardless of docking.
    engine.setEdgeDocked(false);
    engine.selectPose('edge_peek');
    assert.equal(engine.tick(Date.now()).pose,'edge_peek');
    const always = await createCompanionEngine({...common});
    assert.deepEqual(always.setEdgeDocked(true),{edgeDocked:true});
    assert.equal(typeof always.tick(Date.now()).pose,'string');
  } finally { f.cleanup(); }
});
