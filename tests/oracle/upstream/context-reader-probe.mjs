import {pluginPath} from './plugin-path.mjs';
// Exercise context read/poll behavior against the pinned upstream engine.
import {utimesSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=pluginPath();
const {createContextEngine}=await import(pathToFileURL(join(plugin,'scripts/context-engine.mjs')).href);
// API value estimates are not ported yet.
function ported(summary){delete summary.apiValue;delete summary.apiByProvider;return summary;}
const {home,appData,initial,changed}=JSON.parse(process.argv[2]);
const brain=join(appData,'brain'),file=join(brain,'conv','.system_generated','logs','transcript.jsonl');
const state=join(appData,'antigravity_state.pbtxt');
/** @param {string} text @param {number} time */
function put(text,time){writeFileSync(file,text);utimesSync(file,time,time);}
put(initial,1700000000);utimesSync(state,1700000000,1700000000);
let now=100;const engine=createContextEngine({directory:brain,home,clock:()=>now,pollMs:1200});
const target=engine.select('conv',appData,'a');
/** @param {string} activity */
function read(activity){const value=engine.read(target,activity);delete value.etag;return ported(value);}
const rows=[read('a')];put(changed,1700000100);now=500;rows.push(read('a'));now=600;rows.push(read('b'));now=700;rows.push(read('b'));
// Preserve the transcript fingerprint while invalidating the model fingerprint.
put(changed.replace('hello world','{:::}::::::'),1700000100);
writeFileSync(state,'last_selected_agent_model: MODEL_PLACEHOLDER_M16\n\n');utimesSync(state,1700000200,1700000200);
now=800;rows.push(read('c'));
process.stdout.write(JSON.stringify(rows));
