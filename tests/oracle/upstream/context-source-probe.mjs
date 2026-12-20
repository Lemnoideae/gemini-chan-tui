import {pluginPath} from './plugin-path.mjs';
// Probe the real upstream wrapper, not just its engine helpers.
// No database-backed cases: decision-3 approves the intended difference recorded in
// .agent-workflow/261210-2108-p3-engine/261211-1351-go-2e-progress.md.
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=pluginPath();
const {createContextSource}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/context.mjs')).href);
// API value estimates are not ported yet.
function ported(summary){delete summary.apiValue;delete summary.apiByProvider;return summary;}
const {active,home,app,other}=JSON.parse(process.argv[2]);let now=0;
const source=createContextSource({activeConversationFile:active,home,clock:()=>now,pollMs:1200});
/** @param {string|null} id @param {number} at @param {Record<string,unknown>} extra */
const foreground=(id,at,extra={})=>({conversationId:id,activatedAt:at,updatedAt:at,appDataDir:app,...extra});
const steps=[
 {now:100,active:foreground('a',100),hook:null,kind:'implicit'},
 {now:200,active:foreground('b',200),hook:{conversationId:'a',eventId:'a1',updatedAt:190},kind:'implicit'},
 {now:6000,active:foreground('b',200),hook:{conversationId:'a',eventId:null,updatedAt:5990},kind:'implicit'},
 {now:6100,active:foreground(null,6100,{explicitEmpty:true}),hook:{conversationId:'a',eventId:'a2',updatedAt:6090},kind:'implicit'},
 {now:6200,active:foreground('a',6200),hook:{conversationId:'a',eventId:'a2',updatedAt:6190},kind:'id',id:'b'},
 {now:6300,active:foreground('a',6300),hook:null,kind:'empty'},
 {now:6400,active:foreground('a',6400),hook:null,kind:'id',id:'invalid/id'},
 {now:6500,active:foreground('a',6500),hook:{eventId:'x',updatedAt:6400},kind:'id',id:'b',scope:other},
 {now:6600,active:foreground('a',6600),hook:{eventId:'x',updatedAt:6400},kind:'id',id:'b',scope:other}
];
for(const step of steps){now=step.now;writeFileSync(active,JSON.stringify(step.active));const id=step.kind==='implicit'?undefined:step.kind==='empty'?null:step.id;const target=source.select(id,step.hook,step.scope);const summary=source.read(target,step.hook?.eventId??step.hook?.updatedAt);delete summary.etag;ported(summary);Object.assign(step,{result:{target:{id:target.id??null,brain:target.brain??null,appData:target.appDataDir??null},summary}});}
process.stdout.write(JSON.stringify(steps));
