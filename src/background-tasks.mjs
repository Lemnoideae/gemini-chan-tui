import { readdirSync, readlinkSync, statSync } from 'node:fs';
import { join } from 'node:path';

/** @param {{tasksDirHint: string | null, backgroundStartedAt: number, now: number}} args */
export function probeBackgroundTasks({tasksDirHint, now}) {
  if (tasksDirHint) {
    try {
      for (const name of readdirSync(tasksDirHint)) {
        if (!/^task-.*\.log$/.test(name)) continue;
        const age = now - statSync(join(tasksDirHint, name)).mtimeMs;
        if (age >= 0 && age < 60000) return true;
      }
    } catch {}
  }
  if (process.platform === 'linux') {
    try {
      for (const pid of readdirSync('/proc')) {
        if (!/^\d+$/.test(pid)) continue;
        let fds;
        try { fds = readdirSync(`/proc/${pid}/fd`); } catch { continue; }
        for (const fd of fds) {
          try {
            const path = readlinkSync(`/proc/${pid}/fd/${fd}`);
            if (/\/\.system_generated\/tasks\/task-[^/]*\.log$/.test(path) && (!tasksDirHint || path.startsWith(`${tasksDirHint}/`))) return true;
          } catch {}
        }
      }
    } catch {}
  }
  return false;
}
/** @param {{checkIntervalMs?: number, idleTimeoutMs?: number, staleCheckGraceMs?: number, probeActiveTasks?: typeof probeBackgroundTasks}} [options] */
export function createBackgroundTaskMonitor({checkIntervalMs = 2000, idleTimeoutMs = 600000, staleCheckGraceMs = 30000, probeActiveTasks = probeBackgroundTasks} = {}) {
  let started = 0;
  let checked = -Infinity;
  let alive = false;
  let completedStart = -1;
  /** @param {{event?: string, fullyIdle?: boolean | null, backgroundTasksActive?: boolean, backgroundStartedAt?: number | null, tasksDirHint?: string | null} | null} hint @param {boolean} running @param {number} now */
  return function monitor(hint, running, now) {
    if (!running || hint?.backgroundTasksActive === false || hint?.event === 'SessionStart' || (hint?.event === 'Stop' && hint.fullyIdle !== false)) { alive = false; if (started) completedStart = started; return false; }
    const nextStart = hint?.backgroundStartedAt;
    if (hint?.backgroundTasksActive && typeof nextStart === 'number' && nextStart !== completedStart && nextStart !== started) { started = nextStart; alive = true; checked = -Infinity; }
    if (!alive) return false;
    if (now - started >= idleTimeoutMs) { alive = false; completedStart = started; return false; }
    if (now - checked >= checkIntervalMs) {
      checked = now;
      if (!probeActiveTasks({tasksDirHint: hint?.tasksDirHint ?? null, backgroundStartedAt: started, now}) && now - started >= staleCheckGraceMs) { alive = false; completedStart = started; }
    }
    return alive;
  };
}
