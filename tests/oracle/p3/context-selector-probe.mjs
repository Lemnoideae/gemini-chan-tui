// Exercise cached implicit selection and explicit-ID bypass with a deterministic clock.
import {mkdirSync,rmSync,utimesSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {createContextEngine}=await import(pathToFileURL(join(plugin,'scripts/context-engine.mjs')).href);
const {appData,home}=JSON.parse(process.argv[2]);delete process.env.ANTIGRAVITY_EXECUTABLE_DATA_DIR;
const brain=join(appData,'brain');
/** @param {string} id @param {number} time */
function make(id,time){const logs=join(brain,id,'.system_generated','logs');mkdirSync(logs,{recursive:true});const file=join(logs,'transcript.jsonl');writeFileSync(file,'{}\n');utimesSync(file,time,time);}
make('one',1700000000);let now=100;const engine=createContextEngine({directory:brain,home,clock:()=>now,pollMs:1200});
/** @param {string | undefined} id @param {string} activity */
function select(id,activity){const t=engine.select(id,appData,activity);return {conversation:t.id??null,unspecified:t.id===undefined,brain:t.brain??null,appData:t.appDataDir??null};}
const rows=[select(undefined,'a')];make('two',1700000200);now=500;rows.push(select(undefined,'a'));now=600;rows.push(select(undefined,'b'));now=650;rows.push(select('one','b'));rmSync(join(brain,'two'),{recursive:true});now=700;rows.push(select(undefined,'b'));now=1800;rows.push(select(undefined,'b'));process.stdout.write(JSON.stringify(rows));
