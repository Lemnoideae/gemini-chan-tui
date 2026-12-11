// Source arbitration helpers extracted from the frozen local companion implementation.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-engine-selection-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');
try {
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name @param {string} ending */
 function body(name,ending='\n}') {const start=source.indexOf(`function ${name}(`);const end=source.indexOf(ending,start);if(start<0||end<0)throw new Error(`missing ${name}`);return source.slice(start,end+ending.length);}
 const {isTelemetryCancellingHookWork}=await import(pathToFileURL(join(root,'src/state.mjs')).href);
 const {WORK_POOLS}=await import(pathToFileURL(join(root,'src/tool-classifier.mjs')).href);
 const preamble=[body('compactTokens'),...['resolveFallbackContext','resolveTelemetryState','resolveActiveTelemetryState','resolveActiveHookWork','shouldFollowTask'].map(name=>body(name,'\n  }'))].join('\n');
 const now=100000;
 /** @type {any[]} */ const rows=[];
 for(const ctx of [null,{available:false},{available:true},{available:true,conversationId:'conv',usedTokens:1100,limit:200000,percent:32.7,usedLabel:'1.1k',limitLabel:'200k',cacheHitPercent:12.5,modelLabel:'Gemini'},
  {available:true,usedTokens:510,limitTokens:512000,percent:0,modelLabel:'Default'}, {available:true,usedTokens:0,limit:0,cacheHitPercent:0}])for(const selection of [null,'selected']){
   const env={contextSource:{select:()=>({id:selection}),read:()=>ctx},hookState:null,telemetry:null,WORK_POOLS,leasedWork:()=>null,backgroundTasksActive:false,activeHint:null,config:{autoMode:true,pinned:null},isTelemetryCancellingHookWork};
   const result=runInNewContext(`${preamble}\nresolveFallbackContext()`,env);rows.push({kind:'context',ctx,selection,result});}
 for(const state of [null,'working','tool_use','reviewing','error','idle'])for(const updated of [null,now-15000,now-14999,now+100]){
   const telemetry={agent_state:state,updatedAt:updated};const env={telemetry};const result=runInNewContext(`${body('resolveTelemetryState','\n  }')}\n${body('resolveActiveTelemetryState','\n  }')}\nresolveActiveTelemetryState(${now})`,env);rows.push({kind:'telemetry',telemetry,now,result});}
 const hook={updatedAt:1000,conversationId:'c'};
 for(const work of [null,'coding'])for(const background of [false,true])for(const hint of [null,{updatedAt:-1001,phase:'reading'},{updatedAt:-1000,phase:'notes'},{updatedAt:1000,phase:'invalid'}])for(const telemetry of [null,{updatedAt:1100,agent_state:'idle',conversation_id:'c'},{updatedAt:1100,agent_state:'idle',conversation_id:'other'}]){
  const env={hookState:hook,telemetry,activeHint:hint,backgroundTasksActive:background,leasedWork:()=>work,isTelemetryCancellingHookWork,WORK_POOLS};
  const result=runInNewContext(`${body('resolveActiveHookWork','\n  }')}\nresolveActiveHookWork(${now})`,env);rows.push({kind:'hook',hook,telemetry,hint,background,work,result});}
 for(const auto of [false,true])for(const pinned of [null,'sleeping','coding'])for(const work of [null,'coding'])for(const state of [null,'error','reading']){
  const result=runInNewContext(`${body('shouldFollowTask','\n  }')}\nshouldFollowTask(work,state)`,{config:{autoMode:auto,pinned},work,state});rows.push({kind:'follow',auto,pinned,work,state,result});}
 const output=JSON.stringify(rows,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/engine-selection.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('engine selection vectors differ');console.log('engine selection vectors OK');}else{writeFileSync(dest,output);console.log('wrote engine selection vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
