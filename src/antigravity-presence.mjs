import { readdirSync, readFileSync } from 'node:fs';
import { basename } from 'node:path';

/** @returns {{pid: number, comm: string, argv: string[]}[] | null} */
export function scanAntigravityProcesses() {
  if (process.platform !== 'linux') return null;
  let entries;
  try { entries = readdirSync('/proc'); } catch { return null; }
  const result = [];
  for (const entry of entries) {
    if (!/^\d+$/.test(entry)) continue;
    try {
      const comm = readFileSync(`/proc/${entry}/comm`, 'utf8').trim();
      const argv = readFileSync(`/proc/${entry}/cmdline`, 'utf8').split('\0').filter(Boolean);
      result.push({pid:Number(entry), comm, argv});
    } catch {}
  }
  return result;
}
/** @param {{checkIntervalMs?: number, scanProc?: typeof scanAntigravityProcesses, selfPids?: number[]}} [options] */
export function createAntigravityDetector({checkIntervalMs = 2000, scanProc = scanAntigravityProcesses, selfPids = []} = {}) {
  let last = -Infinity;
  let running = false;
  const excluded = new Set([process.pid, ...selfPids]);
  /** @param {number} now @param {{updatedAt?: number} | null} [hook] @param {{updatedAt?: number} | null} [telemetry] */
  return function detect(now, hook = null, telemetry = null) {
    if (now - last < checkIntervalMs) return running;
    last = now;
    const entries = scanProc();
    if (entries === null) {
      running = [hook?.updatedAt, telemetry?.updatedAt].some(t => typeof t === 'number' && Number.isFinite(t) && t <= now && now - t < 15000);
      return running;
    }
    running = entries.some(({pid, comm, argv}) => !excluded.has(pid) && !argv.some(arg => /gemini-chan-(?:tui|overlay)/i.test(arg)) && (comm === 'agy' || /^(?:antigravity|antigravity-cli|antigravity-ide|language_server_linux.*)$/i.test(basename(argv[0] || ''))));
    return running;
  };
}
