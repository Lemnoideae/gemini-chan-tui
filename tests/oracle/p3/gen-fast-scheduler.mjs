// Deterministic scripts against the actual exported companion scheduler.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-fast-scheduler-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');
try {
 const {createFastPoseScheduler}=await import(pathToFileURL(join(root,'src/state.mjs')).href);
 const scripts=[
  {config:{},calls:[
   {next:'thinking',now:0},{next:'thinking',now:4949,peek:true},{next:'thinking',now:4950,peek:true},{next:'thinking',now:4950},
   {next:'thinking',now:9950},{next:'idle',now:9951},{next:'coding',now:10000},{next:'error',now:10001},{next:'coding',now:10002,opts:{recovering:true}},{next:'coding',now:10003}]},
  {config:{minPoseDwellMs:2800,workToIdleHoldMs:2200,workPoseMs:5000},calls:[
   {next:'coding',now:100},{next:'thinking',now:200},{next:'thinking',now:200,peek:true},{next:'thinking',now:2900},
   {next:'idle',now:3000},{next:'idle',now:5199},{next:'idle',now:5200},{next:'coding',now:6000},{next:'done',now:6001},
   {next:'reading',now:6002},{next:'error',now:6003,opts:{work:'coding'}},{next:'idle',now:6004,opts:{immediate:true}}]},
  {config:{workPoseMs:100,minPoseDwellMs:0},calls:[
   {next:'coding',now:0,opts:{work:null}},{next:'idle',now:1,opts:{work:'custom'}},{next:'idle',now:51,opts:{work:'custom'},peek:true},
   {next:'idle',now:51,opts:{work:'custom'}},{next:'idle',now:52,opts:{work:'custom',recovering:true}},{next:'coding',now:53,opts:{work:''}},
   {next:'searching',now:54},{next:'searching',now:104},{next:'searching',now:154},{next:'searching',now:204},{next:'searching',now:254},{next:'searching',now:304}]}];
 for(const phase of ['thinking','coding','notes','running','wrench','reading','searching','holo_desk','holo_panels'])
  scripts.push({config:{workPoseMs:100,minPoseDwellMs:0},calls:Array.from({length:6},(_,i)=>({next:phase,now:i*50}))});
 const results=scripts.map(script=>{let calls=0;const scheduler=createFastPoseScheduler({...script.config,random:()=>{calls++;return 0.5;}});
  return {...script,calls:script.calls.map(call=>{const opts=call.opts??{};const result=call.peek?scheduler.peek(call.next,call.now,opts):scheduler(call.next,call.now,opts);return {...call,result,rngCalls:calls};})};});
 const output=JSON.stringify(results,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/fast-scheduler.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('fast scheduler vectors differ');console.log('fast scheduler vectors OK');}else{writeFileSync(dest,output);console.log('wrote fast scheduler vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
