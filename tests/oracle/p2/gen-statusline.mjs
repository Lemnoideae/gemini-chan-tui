// Purely synthetic statusline oracle. Each input gets a fresh isolated HOME and data directory.
import {mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync, rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '../../..');
const script = join(repo, 'bin/statusline-bridge.mjs');
const preload = join(here, 'statusline-clock.mjs');
const now = 1700000000000;
let seed = 0x128c4f39;
function next() {seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; return seed;}
/** @template T @param {T[]} a @returns {T} */
function pick(a) {return a[Math.floor(next() / 4294967296 * a.length)];}
/** @typedef {{stdin?:string,stdin_hex?:string,state:string|null,now:number,silent:string,lonely:boolean,cliSafe:boolean,stdout?:string,telemetry?:string|null}} Case */
/** @type {Case[]} */ const cases = [];
/** @param {unknown} payload @param {string|null} state @param {number} clock @param {string} silent */
function add(payload, state = null, clock = now, silent = '') {
  cases.push({stdin:JSON.stringify(payload),state,now:clock,silent,lonely:false,cliSafe:state === null});
}
/** @param {string} stdin @param {boolean} lonely */
function raw(stdin, lonely = false) {cases.push({stdin,state:null,now,silent:'',lonely,cliSafe:true});}
/** @param {unknown} v */
function state(v) {return JSON.stringify(v);}
const states = [null, 'not-json', '\ufeff{}', state(null), state(4), state('hello'), state([]), state({}),
  state({latestConversationId:'a',sessions:{a:{state:'fresh',updatedAt:now}}}),
  state({latestConversationId:'a',sessions:{a:{state:'future',updatedAt:now+86400000}}}),
  state({latestConversationId:'a',sessions:{a:{state:'stale',updatedAt:now-1800000}}}),
  state({latestConversationId:'a',sessions:{a:{state:'near',updatedAt:now-1799999}}}),
  state({latestConversationId:'a',sessions:{a:{state:['😀','busy'],updatedAt:now}}}),
  state({latestConversationId:'a',sessions:{a:{state:{toString:1},updatedAt:now}}}),
  state({latestConversationId:'a',sessions:{a:{state:'\u001b[31mred\u001b[0m',updatedAt:now}}}),
  state({latestConversationId:'constructor',sessions:{}}),
  state({latestConversationId:{toString:1},sessions:{}}),
  state({latestConversationId:{toString:1},sessions:null}),
  state({latestConversationId:'a',sessions:[{state:'zero',updatedAt:now}]}),
  state({latestConversationId:'0',sessions:[{state:'zero',updatedAt:now}]}),
  state({latestConversationId:'x',sessions:'abc'})];
const contexts = [null, 1, 'text', [], {}, {used_percentage:0}, {used_percentage:-0.5}, {used_percentage:64.5}, {used_percentage:84.5}, {used_percentage:100}, {used_percentage:1e21}, {used_percentage:'12'},
  {used_percentage:50,context_window_size:2500000,total_input_tokens:1250000}, {used_percentage:50,context_window_size:200000,total_input_tokens:99950},
  {used_percentage:25,context_window_size:1000}, {used_percentage:25,context_window_size:-1}, {used_percentage:25,context_window_size:'1000'},
  {used_percentage:25,context_window_size:100,total_input_tokens:1e308,total_output_tokens:1e308}, {used_percentage:25,context_window_size:100,total_input_tokens:-500,total_output_tokens:1},
  {used_percentage:25,context_window_size:100,total_input_tokens:5,total_output_tokens:'9'}, {used_percentage:25,context_window_size:100,total_input_tokens:'5',total_output_tokens:8}];
const quotas = [null, 0, 'x', true, [], {}, [null,1,'x',false,{remaining_fraction:0.2}],
  {z:{remaining_fraction:0.5},a:{remaining_fraction:0.5}}, JSON.parse('{"10":{"remaining_fraction":0.4},"2":{"remaining_fraction":0.4},"x":{"remaining_fraction":0.4}}'),
  {a:{remaining_fraction:0.249},b:{remaining_fraction:0.5}}, {a:{remaining_fraction:0.245}}, {a:{remaining_fraction:-10}}, {a:{remaining_fraction:1e308}},
  {a:{disabled:[],remaining_fraction:0},b:{disabled:false,remaining_fraction:0.5}}, {a:1,b:'a',c:{remaining_fraction:'0.1'},d:{remaining_fraction:0.9}},
  {'\u001b[31mred\u001b[0m😀':{remaining_fraction:0.3}}, {'😀😀😀😀😀':{remaining_fraction:0.8}}];
const widths = [null, 0, 12, 13, 13.1, 13.9, 14, 15, 20, 25.5, 30, 40, 100, '13'];
/** @type {unknown[]} */ const poses = [undefined, 'idle', 'busy', '😀😀😀😀😀😀😀', '\u001b[31mRED\u001b[0m', '\u001b[2Jx', 1, true, [], ['x','y'], {}, {toString:1}, [{toString:1}]];
/** @type {unknown[]} */ const ids = [undefined, '', 'a', '0', 'constructor', 1, true, [], ['a'], {}, {toString:1}];
for (const c of contexts) for (const s of states) add({context_window:c,agent_state:'fallback'}, s);
for (const q of quotas) for (const w of widths) add({quota:q,terminal_width:w,context_window:{used_percentage:72}}, null);
for (const p of poses) for (const w of widths) add({agent_state:p,terminal_width:w,context_window:{used_percentage:33}}, null);
for (const id of ids) for (const s of states) add({conversation_id:id,session_id:'a',agent_state:'fallback'}, s);
for (const v of [null, [], 1, true, 'string']) add(v);
for (const text of ['', '   ', '\ufeff', 'x', '{', 'null', '[]', '"abc"', '\ufeff{"agent_state":"BOM"}', '{"agent_state":"\\ud800"}', '{"agent_state":"\\udc00"}']) raw(text, text.includes('\\ud800') || text.includes('\\udc00'));
cases.push({stdin_hex:Buffer.from([123,34,97,103,101,110,116,95,115,116,97,116,101,34,58,34,0xff,34,125]).toString('hex'),state:null,now,silent:'',lonely:false,cliSafe:true});
for (const silent of ['1','true','0','']) for (const p of [{updatedAt:42,agent_state:'fixed'}, {updatedAt:null}, {}, {agent_state:{toString:1}}]) add(p,null,now,silent);
for (let i=0;i<650;i++) {
  const payload = {context_window:pick(contexts),quota:pick(quotas),terminal_width:pick(widths),agent_state:pick(poses),conversation_id:pick(ids),session_id:pick(ids), ...(i%13 === 0 ? {updatedAt:'payload'} : {})};
  add(payload,pick(states),pick([now,now-1000,now+1800000]),pick(['','','','1','true']));
}
const root = mkdtempSync(join(tmpdir(), 'statusline-oracle-'));
try {
  for (let i=0;i<cases.length;i++) {
    const c = cases[i], dir = join(root,String(i)), data = join(dir,'data');
    mkdirSync(data,{recursive:true});
    if (c.state !== null) writeFileSync(join(data,'state.json'),c.state);
    const input = c.stdin_hex === undefined ? Buffer.from(c.stdin ?? '', 'utf8') : Buffer.from(c.stdin_hex,'hex');
    const child = spawnSync(process.execPath,['--import',preload,script],{input,encoding:'utf8',env:{...process.env,HOME:dir,GEMINI_CHAN_DATA_DIR:data,GEMINI_CHAN_CACHE_DIR:join(dir,'cache'),GEMINI_CHAN_PLUGIN_DIR:join(dir,'plugin'),GEMINI_CHAN_STATUSLINE_SILENT:c.silent,GC_ORACLE_NOW:String(c.now)}});
    if (child.error || child.status !== 0) throw new Error(`case ${i} failed: ${child.error ?? child.stderr}`);
    c.stdout = child.stdout;
    const file = join(data,'cli-telemetry.json');
    c.telemetry = existsSync(file) ? readFileSync(file,'utf8') : null;
  }
} finally {rmSync(root,{recursive:true,force:true});}
const output = JSON.stringify({cases},null,1) + '\n';
const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output') + 1] : join(repo,'crates/gc-core/tests/vectors/statusline.json');
if (process.argv.includes('--check')) {if (readFileSync(dest,'utf8') !== output) throw new Error('statusline vectors differ'); console.log(`statusline vectors OK: ${cases.length}`);} else {writeFileSync(dest,output); console.log(`wrote ${cases.length} statusline vectors`);}
