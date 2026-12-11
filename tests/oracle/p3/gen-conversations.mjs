// Conversation LRU and shared greeting script.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {createConversationBubbles}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/interactions.mjs')).href);
let calls=0;Math.random=()=>{calls++;return 0.5;};
/** @type {Array<{date:string,scene:string}>} */ const claims=[];const get=createConversationBubbles(/** @param {string} date @param {string} scene */ (date,scene)=>{claims.push({date,scene});return true;});
/** @type {Record<string, number>} */ const visits={};
const steps=[...Array.from({length:16},(_,i)=>({id:String(i),now:i,scene:'morning',date:'2026-01-01'})),
 {id:'0',now:17,scene:'morning',date:'2026-01-01'}, {id:'new',now:18,scene:'morning',date:'2026-01-01'},
 {id:'1',now:19,scene:'late_night',date:'2026-01-01'}, {id:'2',now:20,scene:'morning',date:'2026-01-02'},
 {id:'0',now:21,scene:'late_night',date:'2026-01-01'}];
const rows=steps.map(step=>{
 const item=get(step.id);const wasNew=!Number.isFinite(item.readyAt);if(wasNew)item.readyAt=step.now;
 const before=claims.length;
 const output=item.nextEvent({state:'idle',idleEligible:true,activityAt:0,routine:{greetingScene:step.scene,greetingDateKey:step.date}},step.now);
 visits[step.id]=(visits[step.id]??0)+1;
 return {...step,wasNew,readyAt:item.readyAt,output,calls,claims:claims.slice(before)};
});
const output=JSON.stringify({rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/conversations.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('conversation vectors differ');console.log('conversation vectors OK');}else{writeFileSync(dest,output);console.log('wrote conversation vectors');}
