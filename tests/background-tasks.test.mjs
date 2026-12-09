import test from 'node:test';
import assert from 'node:assert/strict';
import { createBackgroundTaskMonitor } from '../src/background-tasks.mjs';

test('background monitor respects grace, timeout, and new stop generations', () => {
  let active = false;
  const monitor = createBackgroundTaskMonitor({checkIntervalMs:1,staleCheckGraceMs:30,idleTimeoutMs:100,probeActiveTasks:()=>active});
  const hint = {event:'Stop',fullyIdle:false,backgroundTasksActive:true,backgroundStartedAt:100};
  assert.equal(monitor(hint,true,100),true);
  assert.equal(monitor(hint,true,129),true);
  assert.equal(monitor(hint,true,130),false);
  assert.equal(monitor(hint,true,131),false);
  active = true;
  const next = {...hint,backgroundStartedAt:140};
  assert.equal(monitor(next,true,140),true);
  assert.equal(monitor(next,true,240),false);
  assert.equal(monitor({...next,backgroundStartedAt:250},true,250),true);
  assert.equal(monitor({...next,backgroundStartedAt:250, event:'PreInvocation', backgroundTasksActive:false},true,251),false);
  assert.equal(monitor({...next,backgroundStartedAt:250},true,252),false);
  assert.equal(monitor({...next,backgroundStartedAt:260},true,260),true);
  assert.equal(monitor({...next,backgroundStartedAt:260},false,261),false);
});
