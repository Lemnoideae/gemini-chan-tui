// Probe the pinned upstream attribution algorithm without changing the snapshot.
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const dir=mkdtempSync(join(tmpdir(),'gc-ledger-oracle-'));
let summarize;
try {const file=join(dir,'context.mjs');writeFileSync(file,readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8')+'\nexport { summarize };\n');({summarize}=await import(pathToFileURL(file).href));}finally{rmSync(dir,{recursive:true,force:true});}
const user={type:'USER_INPUT',content:'Hello there!'};
const planner={type:'PLANNER_RESPONSE',input_tokens:20000,cache_read_tokens:5000,output_tokens:1000,content:'response',thinking:'thinking',tool_calls:[{name:'read',args:{path:'a'}},{name:'write',args:{path:'b'}}]};
const tool={type:'TOOL_RESULT',content:'{"result":1}'};
const checkpoint={type:'CHECKPOINT',input_tokens:26000,output_tokens:1200};
const cases=[[],[user],[planner],[user,planner,tool,tool],[user,planner,checkpoint],[user,planner,checkpoint,{...planner,input_tokens:8000,cache_read_tokens:1000}],
 [user,planner,{...planner,input_tokens:1000,cache_read_tokens:500}],
 [{type:'CHECKPOINT',content:'short'}, {type:'CHECKPOINT',content:'short2'}],
 [{type:'SYSTEM_MESSAGE',content:'x'.repeat(2000)},user,{...planner,input_tokens:100,cache_read_tokens:0}],
 [planner,{...tool,tool_name:'search'},tool,{type:'GENERIC',content:'abc',tool_name:'search'}],
 [planner,{type:'CHECKPOINT'}, {type:'CHECKPOINT'}, {...planner,input_tokens:3000,cache_read_tokens:0}]];
let seed=0x12345678;const next=()=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed;};
for(let i=0;i<100;i++) {
 /** @type {any[]} */ const steps=[];
 for(let j=0,n=next()%16;j<n;j++) {
  const pick=next()%6;
  if(pick===0)steps.push({type:'USER_INPUT',content:'x'.repeat(next()%300),media:Array(next()%3).fill({})});
  else if(pick===1)steps.push({type:'CHECKPOINT',input_tokens:next()%30000,output_tokens:next()%1000});
  else if(pick===2)steps.push({type:'PLANNER_RESPONSE',input_tokens:next()%30000,cache_read_tokens:next()%8000,output_tokens:next()%3000,content:'y'.repeat(next()%500),tool_calls:[{name:['read','write','search'][next()%3]}]});
  else steps.push({type:['GENERIC','TOOL_RESULT','SYSTEM_MESSAGE'][next()%3],content:'{}'.repeat(next()%100),...(pick===3?{tool_name:['read','write','search'][next()%3]}:{})});
 }
 cases.push(steps);
}
const fields=['usedTokens','buckets','topTools','compactionCount','compactionSavedTokens','cacheReadTokens','cacheHitRate','sessionCacheRate'];
const rows=cases.map(steps=>{const summary=summarize(steps);return {steps,result:Object.fromEntries(fields.map(field=>[field,summary[field]]))};});
const output=JSON.stringify(rows,null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/context-ledger.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('context ledger vectors differ');console.log('context ledger vectors OK');}else{writeFileSync(dest,output);console.log('wrote context ledger vectors');}
