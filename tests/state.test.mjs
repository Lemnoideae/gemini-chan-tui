import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createCompanionEngine } from '../src/state.mjs';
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
