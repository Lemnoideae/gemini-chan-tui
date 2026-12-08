#!/usr/bin/env node
import { chmodSync, mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';

const runtimeDir = process.env.GEMINI_CHAN_DATA_DIR || join(homedir(), '.antigravity-gemini-chan');
const telemetryPath = join(runtimeDir, 'cli-telemetry.json');
const hookStatePath = join(runtimeDir, 'state.json');

/**
 * @template [T=unknown]
 * @param {string} filePath
 * @returns {T | null}
 */
function readJsonSafe(filePath) {
  try {
    return JSON.parse(readFileSync(filePath, 'utf8'));
  } catch {
    return null;
  }
}

/**
 * @param {string} filePath
 * @param {unknown} value
 * @returns {void}
 */
function writeJsonAtomic(filePath, value) {
  mkdirSync(dirname(filePath), { recursive: true, mode: 0o700 });
  const tmpPath = `${filePath}.${process.pid}.${Math.random().toString(36).slice(2)}.tmp`;
  try {
    writeFileSync(tmpPath, JSON.stringify(value) + '\n', { mode: 0o600 });
    renameSync(tmpPath, filePath);
  } catch {
    try {
      unlinkSync(tmpPath);
    } catch {}
  }
}

/**
 * @param {number} n
 * @returns {string}
 */
function compactCount(n) {
  if (!Number.isFinite(n) || n < 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(n >= 100_000 ? 0 : 1)}k`;
  return String(Math.round(n));
}

/**
 * @param {string} str
 * @returns {string}
 */
function stripAnsi(str) {
  return str.replace(/\x1b\[[0-9;]*m/g, '');
}

/**
 * @param {import('../src/types.d.ts').TelemetryPayload} payload
 * @returns {string}
 */
function resolvePose(payload) {
  /** @type {import('../src/types.d.ts').HookStateFile | null} */
  const stateData = readJsonSafe(hookStatePath);
  const convId = payload.conversation_id || payload.session_id || stateData?.latestConversationId;
  const session = convId && stateData?.sessions?.[convId]
    ? stateData.sessions[convId]
    : stateData?.latestConversationId
      ? stateData.sessions?.[stateData.latestConversationId]
      : null;
  if (session?.state && typeof session.updatedAt === 'number' && Number.isFinite(session.updatedAt) && Date.now() - session.updatedAt < 30 * 60_000) {
    return session.state;
  }
  return payload.agent_state || 'idle';
}

/**
 * @param {Record<string, import('../src/types.d.ts').TelemetryQuotaEntry> | undefined} quota
 * @returns {{ id: string; fraction: number } | null}
 */
function resolveLowestQuota(quota) {
  if (!quota || typeof quota !== 'object') return null;
  /** @type {{ id: string; fraction: number } | null} */
  let lowest = null;
  for (const [id, entry] of Object.entries(quota)) {
    if (!entry || entry.disabled) continue;
    if (typeof entry.remaining_fraction !== 'number' || !Number.isFinite(entry.remaining_fraction)) continue;
    if (!lowest || entry.remaining_fraction < lowest.fraction) {
      lowest = { id, fraction: entry.remaining_fraction };
    }
  }
  return lowest;
}

/**
 * @param {import('../src/types.d.ts').TelemetryPayload} payload
 * @returns {string}
 */
function formatLine(payload) {
  const pose = resolvePose(payload);
  const ctx = payload.context_window;
  const parts = [`\x1b[38;5;141m✦ Gemini-chan\x1b[0m \x1b[36m[${pose}]\x1b[0m`];

  if (ctx && typeof ctx.used_percentage === 'number' && Number.isFinite(ctx.used_percentage)) {
    const pct = Math.round(ctx.used_percentage);
    let ctxText = `CTX ${pct}%`;
    if (typeof ctx.context_window_size === 'number' && Number.isFinite(ctx.context_window_size) && ctx.context_window_size > 0) {
      const used = typeof ctx.total_input_tokens === 'number' && Number.isFinite(ctx.total_input_tokens)
        ? ctx.total_input_tokens + (typeof ctx.total_output_tokens === 'number' && Number.isFinite(ctx.total_output_tokens) ? ctx.total_output_tokens : 0)
        : Math.round((ctx.used_percentage / 100) * ctx.context_window_size);
      ctxText += ` (${compactCount(used)}/${compactCount(ctx.context_window_size)})`;
    }
    const color = pct >= 85 ? '\x1b[31m' : pct >= 65 ? '\x1b[33m' : '\x1b[32m';
    parts.push(`${color}${ctxText}\x1b[0m`);
  }

  const lowestQuota = resolveLowestQuota(payload.quota);
  if (lowestQuota) {
    const pct = Math.round(lowestQuota.fraction * 100);
    const color = pct < 25 ? '\x1b[31m' : pct < 50 ? '\x1b[33m' : '\x1b[32m';
    parts.push(`${color}Quota ${pct}% (${lowestQuota.id})\x1b[0m`);
  }

  let line = parts.join(' \x1b[90m│\x1b[0m ');
  const maxWidth = typeof payload.terminal_width === 'number' && Number.isFinite(payload.terminal_width) && payload.terminal_width > 12
    ? payload.terminal_width - 2
    : 0;
  if (maxWidth > 0 && stripAnsi(line).length > maxWidth) {
    // Fallback to compact form without details when narrow.
    const compact = [
      `\x1b[38;5;141m✦\x1b[0m \x1b[36m[${pose}]\x1b[0m`,
      ctx && typeof ctx.used_percentage === 'number' && Number.isFinite(ctx.used_percentage) ? `CTX ${Math.round(ctx.used_percentage)}%` : null,
      lowestQuota ? `Q ${Math.round(lowestQuota.fraction * 100)}%` : null
    ].filter(Boolean).join(' ');
    line = stripAnsi(compact).length <= maxWidth ? compact : stripAnsi(compact).slice(0, maxWidth);
  }
  return line;
}

try {
  const raw = readFileSync(0, 'utf8').trim();
  if (raw) {
    const payload = JSON.parse(raw);
    if (payload && typeof payload === 'object' && !Array.isArray(payload)) {
      writeJsonAtomic(telemetryPath, { updatedAt: Date.now(), ...payload });
      if (process.env.GEMINI_CHAN_STATUSLINE_SILENT !== '1') {
        process.stdout.write(formatLine(payload) + '\n');
      }
    }
  }
} catch {
  // Always succeed so agy never disables statusLine due to transient errors.
}
