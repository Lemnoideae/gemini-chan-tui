// Generates crates/gc-core/tests/vectors/hook.json: what `buildHint` (bin/tui-hook.mjs) returns for
// synthetic payloads and previous hint files (`hints`), and what the whole hook script prints and
// writes for synthetic stdin and hint files (`cli`, P2 plan §3.1, §6, WP-C). The script runs with
// `Date.now` fixed to NOW, in a fresh temporary HOME and data directory; nothing outside it is read
// or written. `--check` compares with the committed file instead of writing it.
//
// Inputs are built from JSON text so that `__proto__` stays an ordinary key, and contain no lone
// surrogates, non-finite numbers or deep nesting (documented P1 parser differences).
import {spawnSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {buildHint, tasksPathFromTranscript} from '../../../bin/tui-hook.mjs';
const repo = join(dirname(fileURLToPath(import.meta.url)), '../../..');
let seed = 0x5be0cd19;
function next() {seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed;}
/** @template T @param {T[]} a @returns {T} */
function pick(a) {return a[next() % a.length];}
/** @param {string} text @returns {any} */
const j = text => JSON.parse(text);
const NOW = 1700000000000;

// ---- buildHint -------------------------------------------------------------------------------
/** @type {{payload: any, previous: any, now: number, expected: string | null}[]} */
const hints = [];
/** @param {any} payload @param {any} previous @param {number} [now] */
function hint(payload, previous, now = NOW) {
  let expected;
  try {
    const result = buildHint(payload, previous, now);
    expected = result === null ? null : JSON.stringify(result);
  } catch (error) {
    if (!(error instanceof TypeError)) throw error;
    expected = 'TypeError';
  }
  hints.push({payload, previous, now, expected});
}
const events = ['PreToolUse', 'PostToolUse', 'PreInvocation', 'PostInvocation', 'SessionStart', 'Stop'];
const old = '{"event":"Stop","tool":"bash","phase":"running","category":"cmd-run","updatedAt":5,"fullyIdle":false,"backgroundTasksActive":true,"backgroundStartedAt":4,"tasksDirHint":"/w/.system_generated/tasks"}';
const previousShapes = [
  'null', '0', '"text"', '[]', '{}', '{"conversations":null}', '{"conversations":0}', '{"conversations":""}',
  '{"conversations":"abc"}', '{"conversations":true}', '{"conversations":7}',
  '{"conversations":[{"updatedAt":3},null,{"updatedAt":5}]}',
  `{"version":1,"conversations":{"c1":${old}}}`,
  `{"conversations":{"b":{"updatedAt":1},"10":{"updatedAt":2},"a":{"updatedAt":3},"2":{"updatedAt":2},"c1":${old}}}`,
  `{"conversations":{${Array.from({length: 20}, (_, i) => `"k${i}":{"updatedAt":${(i * 7) % 11}}`).join(',')}}}`,
  '{"conversations":{"x":{"updatedAt":{"toString":1}},"y":{"updatedAt":2}}}',
  '{"conversations":{"x":{"updatedAt":{"toString":1}}}}',
  '{"conversations":{"c1":{"updatedAt":{"toString":1}},"y":{"updatedAt":2}}}',
  '{"conversations":{"__proto__":{"updatedAt":9},"constructor":1,"toString":{"updatedAt":"8"}}}',
];
const idForms = [
  /** @param {string} e */ e => ({conversationId: 'c1', hookEventName: e}),
  /** @param {string} e */ e => ({conversation_id: 'c1', hook_event_name: e}),
  /** @param {string} e */ e => ({conversationId: null, conversation_id: 'c1', hookEventName: null, hook_event_name: e}),
  /** @param {string} e */ e => ({conversationId: 'c1', conversation_id: 'other', hookEventName: e, hook_event_name: 'Nope'}),
];
for (const event of [...events, 'Other', '', 'stop']) for (const form of idForms) for (const previous of previousShapes) hint(form(event), j(previous));
for (const event of [1, null, ['Stop'], {}]) hint(j(`{"conversationId":"c1","hookEventName":${JSON.stringify(event)}}`), null);
for (const payload of ['[]', '"text"', '5', 'true', 'false', '{}', '["c1"]']) hint(j(payload), null);

const ids = ['', 'a', 'x'.repeat(128), 'x'.repeat(129), 'a b', 'a.b', 'a/b', '__proto__', 'constructor', 'prototype', 'toString', 'valueOf', 'hasOwnProperty', '0', '1', '4294967295', 'length', 'é', 'a\n', 'A-z_9'];
const idPrevious = ['null', '{"conversations":{}}', '{"conversations":["p","q"]}', '{"conversations":"pq"}', `{"conversations":{"0":${old},"length":${old},"toString":${old}}}`, '{"conversations":[]}'];
for (const id of [...ids, 5, null, true, ['c1'], {}]) for (const event of ['Stop', 'PreToolUse']) for (const previous of idPrevious) {
  hint(j(`{"conversationId":${JSON.stringify(id)},"hookEventName":"${event}"}`), j(previous));
}
const calls = [
  '{"toolCall":{"name":"write_file","args":{"path":"/w/a.md"}}}',
  '{"toolCall":{"name":"run_command","arguments":{"CommandLine":"git status"}}}',
  '{"toolCall":{"name":"run_command","args":null,"arguments":null,"input":{"command":"npm test"}}}',
  '{"toolCall":{"name":null},"tool_name":"read_file","tool_input":{"path":"/w/x.rs"}}',
  '{"tool_name":"bash","tool_input":{"command":"rg x"}}',
  '{"toolCall":null,"tool_name":"grep_search"}',
  '{"toolCall":"text","tool_name":"view_file"}',
  '{"toolCall":["write_file"],"tool_name":"edit_file","tool_input":{"path":"/w/c.json"}}',
  '{"toolCall":{"name":"MCP:srv:Read_File ","args":{"path":"/w/notes.txt"}}}',
  '{"toolCall":{"name":5}}',
  '{"toolCall":{}}',
  '{}',
];
for (const call of calls) for (const event of ['PreToolUse', 'PostToolUse', 'Stop']) for (const previous of ['null', `{"conversations":{"c1":${old}}}`]) {
  hint({...j(call), conversationId: 'c1', hookEventName: event}, j(previous));
}
for (const num of ['0', '-0', '0.0', '"0"', '1', 'null', 'false', '[0]', 'missing']) for (const event of ['PreInvocation', 'PostInvocation']) for (const previous of ['null', `{"conversations":{"c1":${old}}}`]) {
  const payload = j(`{"conversationId":"c1","hookEventName":"${event}"${num === 'missing' ? '' : `,"invocationNum":${num}`}}`);
  hint(payload, j(previous));
}
for (const idle of ['false', 'true', 'null', '0', '"false"', '[]', 'missing']) for (const previous of ['null', `{"conversations":{"c1":${old}}}`, '{"conversations":{"c1":{"backgroundTasksActive":"true","backgroundStartedAt":0}}}']) {
  hint(j(`{"conversationId":"c1","hookEventName":"Stop"${idle === 'missing' ? '' : `,"fullyIdle":${idle}`}}`), j(previous));
}
const transcripts = [
  '/w/.system_generated/logs/transcript.jsonl', '/w/.system_generated/logs/transcript-12.jsonl', '/w/x/../.system_generated/logs/transcript_a.jsonl',
  '//w//.system_generated/./logs/transcript.jsonl', '/.system_generated/logs/transcript.jsonl', 'w/.system_generated/logs/transcript.jsonl',
  '/w/.system_generated/logs/transcript.json', '/w/.system_generated/logs/Transcript.jsonl', '/w/.system_generated/log/transcript.jsonl',
  '/w/system_generated/logs/transcript.jsonl', '/w/.system_generated/logs/transcript.jsonl/', '/w/.system_generated/logs/a/transcript.jsonl',
  '/w\n/.system_generated/logs/transcript.jsonl', '/w /.system_generated/logs/transcript.jsonl', '/w/.system_generated/logs/transcript\n.jsonl',
  '/a/.system_generated/b/.system_generated/logs/transcript.jsonl', '/w/.system_generated/logs/transcript.jsonl\n', '/유니/.system_generated/logs/transcript 1.jsonl',
  '', '/',
];
const hintsOld = ['null', '"/old/tasks"', '""', '0', '{"a":1}'];
for (const t of [...transcripts, 5, null]) for (const oldHint of hintsOld) for (const alias of ['transcriptPath', 'transcript_path']) {
  hint(j(`{"conversationId":"c1","hookEventName":"SessionStart","${alias}":${JSON.stringify(t)}}`), j(`{"conversations":{"c1":{"tasksDirHint":${oldHint}}}}`));
}
hint(j('{"conversationId":"c1","hookEventName":"Stop","transcriptPath":null,"transcript_path":"/w/.system_generated/logs/transcript.jsonl"}'), null);
hint(j('{"conversationId":"c1","hookEventName":"Stop","transcriptPath":5,"transcript_path":"/w/.system_generated/logs/transcript.jsonl"}'), null);
const oldEntries = ['null', '0', '1', '""', '"s"', 'true', '[]', '[1]', '{}', '{"tool":1,"phase":{},"category":[],"backgroundStartedAt":"x"}', '{"tool":null,"backgroundTasksActive":1}', '{"backgroundTasksActive":true,"backgroundStartedAt":null}', '{"toString":1,"tool":"t"}', '{"__proto__":{"tool":"inherited"}}'];
for (const entry of oldEntries) for (const event of events) hint(j(`{"conversationId":"c1","hookEventName":"${event}","toolCall":{"name":"read_file"}}`), j(`{"conversations":{"c1":${entry}}}`));
for (const now of [0, 1, 1.5, 8.64e15, 1e21, 123456789012345]) for (const event of ['Stop', 'PreInvocation']) {
  hint(j(`{"conversationId":"c1","hookEventName":"${event}","fullyIdle":false,"invocationNum":0}`), j(`{"conversations":{"c1":${old}}}`), now);
}

// Sorting: random lists, `NaN` and equal keys included, exercise V8's run detection and binary
// insertion (fewer than 64 entries) and ordinary stable sorting (64 or more, keys never `NaN`).
const nanKeys = ['"abc"', '{}', '[1,2]', '"0x1g"', 'undefined'];
const numberKeys = ['0', '1', '2', '3', '-1', '1.5', '"7"', '" 4 "', '"0x10"', '""', 'null', 'false', 'true', '[5]', '[]', '"Infinity"', '"-Infinity"', '1e300', '-0'];
/** @param {number} size @param {boolean} nan */
function randomList(size, nan) {
  const keys = nan ? [...numberKeys, ...nanKeys] : numberKeys;
  const items = [];
  for (let i = 0; i < size; i += 1) {
    const key = pick(keys);
    const shape = next() % 12;
    const value = shape === 0 ? pick(['null', '5', '"s"', '[]']) : key === 'undefined' ? `{"n":${i}}` : `{"n":${i},"updatedAt":${key}}`;
    items.push(`"${pick(['k', 'c', '', 'x_'])}${next() % 3 === 0 ? i : `n${i}`}":${value}`);
  }
  return `{"conversations":{${items.join(',')}}}`;
}
for (let i = 0; i < 360; i += 1) {
  const size = i < 300 ? next() % 40 : 64 + (next() % 20);
  const previous = j(randomList(size, i < 300));
  const event = pick([...events, 'Other']);
  const id = pick(['c1', 'k1', 'n1', 'kn2', '3', 'x_n0']);
  hint(j(`{"conversationId":"${id}","hookEventName":"${event}","fullyIdle":${pick(['false', 'true'])},"invocationNum":${pick(['0', '1'])}}`), previous, pick([NOW, 1, 0]));
}
// Up to 16 entries, so that keeping 15 hides little of the order: every V8 path (binary insertion
// alone up to 7, a natural run first from 8) with `NaN` keys.
for (let i = 0; i < 400; i += 1) {
  hint(j('{"conversationId":"c1","hookEventName":"Stop"}'), j(randomList(2 + (next() % 15), true)));
}
/** @type {{value: unknown, expected: string | null}[]} */
const transcriptVectors = [...transcripts, 5, null, ['/w/.system_generated/logs/transcript.jsonl']].map(value => ({value, expected: tasksPathFromTranscript(value)}));

// ---- CLI -------------------------------------------------------------------------------------
/** @typedef {'missing' | 'file' | 'dir' | 'no-data-dir'} Setup */
/** @type {{name: string, stdin: string, setup: Setup, before?: string, expected: {stdout: string, after: string | null, mode: number | null, status: number}}[]} */
const cli = [];
/** @param {string} name @param {Buffer} stdin @param {Setup} setup @param {Buffer} [before] */
function runCli(name, stdin, setup, before) {
  const home = mkdtempSync(join(tmpdir(), 'gc-hook-'));
  try {
    const data = join(home, 'data');
    const path = join(data, 'tui-hook-hint.json');
    if (setup !== 'no-data-dir') mkdirSync(data, {mode: 0o700});
    if (setup === 'file' && before) writeFileSync(path, before, {mode: 0o600});
    if (setup === 'dir') mkdirSync(path);
    const result = spawnSync(process.execPath, ['--import', `data:text/javascript,Date.now=()=>${NOW}`, join(repo, 'bin/tui-hook.mjs')], {
      input: stdin, env: {HOME: home, GEMINI_CHAN_DATA_DIR: data, PATH: process.env.PATH}, encoding: 'buffer',
    });
    const file = setup === 'dir' ? null : (() => {try {return readFileSync(path);} catch {return null;}})();
    cli.push({
      name, stdin: stdin.toString('hex'), setup, before: before?.toString('hex'),
      expected: {stdout: result.stdout.toString('utf8'), after: file?.toString('hex') ?? null, mode: file ? statSync(path).mode & 0o777 : null, status: result.status ?? -1},
    });
  } finally {
    rmSync(home, {recursive: true, force: true});
  }
}
const b = (/** @type {string} */ s) => Buffer.from(s, 'utf8');
const prevFile = b(`{"version":1,"activeConversationId":"c1","updatedAt":5,"conversations":{"c1":${old},"7":{"updatedAt":1}}}\n`);
/** @type {[string, Buffer][]} */
const stdins = [
  ['empty', b('')], ['invalid', b('{')], ['null', b('null')], ['array', b('[]')], ['string', b('"x"')],
  ['bom', Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), b('{"conversationId":"c1","hookEventName":"Stop"}')])],
  ['bad-utf8', Buffer.concat([b('{"conversationId":"c1","hookEventName":"PreToolUse","toolCall":{"name":"read_file","args":{"path":"/w/'), Buffer.from([0xff, 0xfe]), b('.md"}}}')])],
  ['bad-utf8-outside', Buffer.concat([b('{"conversationId":"c1"'), Buffer.from([0xff]), b('}')])],
  ['whitespace', b(' \n\t{"conversationId":"c1","hookEventName":"SessionStart"}\r\n ')],
  ['snake', b('{"conversation_id":"c2","hook_event_name":"PostToolUse","tool_name":"bash","tool_input":{"command":"cargo test"}}')],
  ['pre-tool', b('{"conversationId":"c1","hookEventName":"PreToolUse","toolCall":{"name":"write_file","args":{"path":"/w/a.toml"}}}')],
  ['post-tool', b('{"conversationId":"c1","hookEventName":"PostToolUse","toolCall":{"name":"run_command","args":{"CommandLine":"git diff"}}}')],
  ['pre-invocation', b('{"conversationId":"c1","hookEventName":"PreInvocation","invocationNum":0}')],
  ['pre-invocation-1', b('{"conversationId":"c1","hookEventName":"PreInvocation","invocationNum":1}')],
  ['post-invocation', b('{"conversationId":"c1","hookEventName":"PostInvocation"}')],
  ['session-start', b('{"conversationId":"c1","hookEventName":"SessionStart","transcriptPath":"/w/.system_generated/logs/transcript.jsonl"}')],
  ['stop-busy', b('{"conversationId":"c1","hookEventName":"Stop","fullyIdle":false}')],
  ['stop-idle', b('{"conversationId":"c1","hookEventName":"Stop","fullyIdle":true}')],
  ['unknown-event', b('{"conversationId":"c1","hookEventName":"Notification"}')],
  ['bad-id', b('{"conversationId":"a b","hookEventName":"PreToolUse"}')],
  ['proto-id', b('{"conversationId":"__proto__","hookEventName":"Stop"}')],
  ['event-only-pre', b('{"hookEventName":"PreToolUse"}')],
  ['event-only-stop', b('{"hook_event_name":"Stop"}')],
  ['event-number', b('{"conversationId":"c1","hookEventName":5}')],
  ['unicode', b('{"conversationId":"c1","hookEventName":"PreToolUse","toolCall":{"name":"read_file","args":{"path":"/유니/ /a.md"}}}')],
];
/** @type {[string, Setup, Buffer | undefined][]} */
const setups = [
  ['missing', 'missing', undefined], ['previous', 'file', prevFile], ['no-data-dir', 'no-data-dir', undefined],
];
for (const [name, stdin] of stdins) for (const [setupName, setup, before] of setups) runCli(`${name}/${setupName}`, stdin, setup, before);
const event = b('{"conversationId":"c1","hookEventName":"Stop","fullyIdle":false}');
/** @type {[string, Buffer][]} */
const previousFiles = [
  ['invalid', b('{')], ['empty', b('')], ['bom', Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), prevFile])], ['null', b('null')], ['array', b('[1]')],
  ['typeerror', b('{"conversations":{"a":{"updatedAt":{"toString":1}},"b":{"updatedAt":1}}}')],
  ['many', b(`{"conversations":{${Array.from({length: 30}, (_, i) => `"k${i}":{"updatedAt":${i % 9}}`).join(',')}}}`)],
  ['bad-utf8', Buffer.concat([b('{"conversations":{"c9":{"tool":"'), Buffer.from([0xc3]), b('"}}}')])],
  ['pretty', b('{\n  "conversations": {\n    "c9": {"updatedAt": 3}\n  }\n}\n')],
];
for (const [name, before] of previousFiles) runCli(`previous-${name}`, event, 'file', before);
runCli('hint-path-is-dir', event, 'dir');
runCli('hint-path-is-dir-pre-tool', b('{"conversationId":"c1","hookEventName":"PreToolUse"}'), 'dir');

const output = JSON.stringify({now: NOW, transcripts: transcriptVectors, hints, cli}, null, 1) + '\n';
const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output') + 1] : join(repo, 'crates/gc-core/tests/vectors/hook.json');
if (process.argv.includes('--check')) {if (readFileSync(dest, 'utf8') !== output) throw new Error('hook vectors differ'); console.log('hook vectors OK');} else {writeFileSync(dest, output); console.log(`wrote ${hints.length} hint, ${transcriptVectors.length} transcript and ${cli.length} CLI vectors`);}
