import { existsSync, readFileSync } from 'node:fs';
import { isAbsolute } from 'node:path';
import { writeJsonAtomic } from './paths.mjs';

/** @param {string} value */
function quoteShell(value) { return `'${value.replace(/'/g, `'\\''`)}'`; }
/** @param {string} path @returns {Record<string, unknown>} */
function readHooks(path) {
  if (!existsSync(path)) return {};
  let value;
  try {
    value = JSON.parse(readFileSync(path, 'utf8'));
  } catch (error) {
    throw new Error('Cannot read valid hooks JSON', { cause: error });
  }
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('Invalid hooks file');
  return value;
}
/** @param {{hooksPath: string, hookScriptPath: string, nodePath: string}} options */
export function installUserHook({hooksPath, hookScriptPath, nodePath}) {
  if (!isAbsolute(nodePath) || !isAbsolute(hookScriptPath)) throw new Error('Hook executable paths must be absolute');
  const value = readHooks(hooksPath);
  const hook = { type: 'command', command: `${quoteShell(nodePath)} ${quoteShell(hookScriptPath)}`, timeout: 5 };
  const events = ['SessionStart', 'PreInvocation', 'PreToolUse', 'PostToolUse', 'PostInvocation', 'Stop'];
  value['gemini-chan-tui'] = Object.fromEntries(events.map(event => {
    if (event === 'PreToolUse' || event === 'PostToolUse') return [event, [{ matcher: '*', hooks: [hook] }]];
    return [event, [hook]];
  }));
  writeJsonAtomic(hooksPath, value);
}
/** @param {{hooksPath: string}} options */
export function uninstallUserHook({hooksPath}) {
  if (!existsSync(hooksPath)) return;
  const value = readHooks(hooksPath);
  if (!Object.hasOwn(value, 'gemini-chan-tui')) return;
  delete value['gemini-chan-tui'];
  writeJsonAtomic(hooksPath, value);
}
