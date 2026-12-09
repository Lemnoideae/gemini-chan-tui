#!/usr/bin/env node
import { readFileSync, realpathSync } from 'node:fs';
import { normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { getPaths, readJson, writeJsonAtomic } from '../src/paths.mjs';
import { classifyToolCall } from '../src/tool-classifier.mjs';

/** @param {unknown} value @returns {string | null} */
export function tasksPathFromTranscript(value) {
  if (typeof value !== 'string' || !value.startsWith('/')) return null;
  const path = normalize(value);
  const match = path.match(/^(.*\/\.system_generated)\/logs\/transcript[^/]*\.jsonl$/);
  return match ? `${match[1]}/tasks` : null;
}
/** @param {Record<string, any>} payload @param {any} previous @param {number} now */
export function buildHint(payload, previous, now) {
  const id = payload.conversationId ?? payload.conversation_id;
  if (typeof id !== 'string' || !/^[a-zA-Z0-9_-]{1,128}$/.test(id) || id === '__proto__' || id === 'constructor' || id === 'prototype') return null;
  const rawEvent = payload.hookEventName ?? payload.hook_event_name;
  const event = typeof rawEvent === 'string' ? rawEvent : '';
  const allowed = new Set(['PreToolUse','PostToolUse','PreInvocation','PostInvocation','SessionStart','Stop']);
  if (!allowed.has(event)) return null;
  const old = previous?.conversations?.[id] || {};
  /** @type {{event: string, tool: string | null, phase: string | null, category: string | null, updatedAt: number, fullyIdle: boolean | null, backgroundTasksActive: boolean, backgroundStartedAt: number | null, tasksDirHint: string | null}} */
  const entry = { event, tool: old.tool ?? null, phase: old.phase ?? null, category: old.category ?? null, updatedAt: now, fullyIdle: null, backgroundTasksActive: old.backgroundTasksActive === true, backgroundStartedAt: old.backgroundStartedAt ?? null, tasksDirHint: tasksPathFromTranscript(payload.transcriptPath ?? payload.transcript_path) || old.tasksDirHint || null };
  if (event === 'PreToolUse' || event === 'PostToolUse') Object.assign(entry, classifyToolCall({toolName: payload.toolCall?.name ?? payload.tool_name, args: payload.toolCall?.args ?? payload.toolCall?.arguments ?? payload.toolCall?.input ?? payload.tool_input}));
  if (event === 'PreInvocation' && payload.invocationNum === 0) Object.assign(entry, {phase:'thinking', category:'thinking', backgroundTasksActive:false, backgroundStartedAt:null});
  if (event === 'SessionStart') Object.assign(entry, {tool:null, phase:null, category:null, backgroundTasksActive:false, backgroundStartedAt:null});
  if (event === 'Stop') {
    entry.fullyIdle = payload.fullyIdle !== false;
    if (payload.fullyIdle === false) Object.assign(entry, {backgroundTasksActive:true, backgroundStartedAt:now, phase:'running', category:'background-tasks'});
    else Object.assign(entry, {backgroundTasksActive:false, backgroundStartedAt:null, phase:null, category:null});
  }
  const conversations = Object.fromEntries(Object.entries(previous?.conversations || {}).filter(([key]) => key !== id).sort((a,b) => Number(b[1]?.updatedAt || 0) - Number(a[1]?.updatedAt || 0)).slice(0,15));
  conversations[id] = entry;
  return {version:1, activeConversationId:id, updatedAt:now, conversations};
}
function isMainEntry() {
  if (!process.argv[1]) return false;
  try { return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url)); }
  catch { return resolve(process.argv[1]) === fileURLToPath(import.meta.url); }
}
if (isMainEntry()) {
  /** @type {Record<string, any>} */
  let payload = {};
  try { payload = JSON.parse(readFileSync(0, 'utf8')); } catch {}
  const event = payload?.hookEventName ?? payload?.hook_event_name;
  let response = '{}\n';
  if (event === 'PreToolUse') response = '{"decision":"ask"}\n';
  else if (event === 'Stop') response = '{"decision":""}\n';
  process.stdout.write(response);
  try {
    const path = getPaths().hookHintPath;
    const hint = buildHint(payload, readJson(path), Date.now());
    if (hint) writeJsonAtomic(path, hint);
  } catch {}
}
