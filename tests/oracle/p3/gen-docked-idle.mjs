// Stateful docked idle-cycle scripts against the local companion implementation.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-docked-idle-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');
try {
 const {createDockedIdleCycle}=await import(pathToFileURL(join(root,'src/state.mjs')).href);
 const actions=[{id:'edge_peek',idleAmbient:true,oneShot:true},{id:'coffee',idleAmbient:true},{id:'wave',idleAmbient:true,video:'wave.mp4'},{id:'quota_half',idleAmbient:true,oneShot:true}];
 /** @type {{actions: {id:string,idleAmbient:boolean,oneShot?:boolean,video?:string}[],edgeWeight:number,quiet?:number,oneShotMs?:number,clipTimeoutMs?:number,steps:{op:string,now:number,activity?:number,docked?:boolean,id?:string,key?:number|null,low?:boolean,tier?:string,chatter?:boolean}[]}[]} */
 const scripts=[
  {actions,edgeWeight:1,quiet:1000,steps:[
   {op:'resolve',now:0,activity:0,docked:true},{op:'resolve',now:1000,activity:0,docked:true},
   {op:'finish',now:1100,id:'edge_peek',key:999},{op:'cancel',now:1200},{op:'cancel',now:1201},
   {op:'resolve',now:2200,activity:0,docked:true},{op:'resolve',now:20000,activity:0,docked:true},
   {op:'resolve',now:30000,activity:0,docked:false},{op:'resolve',now:300000,activity:0,docked:false}]},
  {actions:[actions[0]],edgeWeight:1,quiet:1000,steps:[
   {op:'resolve',now:0,activity:0,docked:true},{op:'resolve',now:1000,activity:0,docked:true},
   {op:'resolve',now:1001,activity:0,docked:false},{op:'resolve',now:11000,activity:0,docked:true},
   {op:'resolve',now:12000,activity:0,docked:true},{op:'finish',now:12001,id:'edge_peek'},
   {op:'resolve',now:13001,activity:0,docked:true}]},
  {actions:[actions[3]],edgeWeight:0,quiet:1000,steps:[
   {op:'resolve',now:0,activity:0,low:true,tier:'half'},{op:'resolve',now:1000,activity:0,low:true,tier:'half'},
   {op:'resolve',now:2000,activity:0,low:true,tier:'half'},{op:'resolve',now:3000,activity:0,low:true,tier:'half'},
   {op:'finish',now:3001,id:'quota_half',key:null},{op:'resolve',now:3002,activity:0,low:true,tier:'normal'},
   {op:'resolve',now:10000,activity:10000,chatter:false},{op:'resolve',now:11000,activity:10000,low:false,tier:'half'},
   {op:'finish',now:11001,id:'quota_half'}]},
  {actions,edgeWeight:0.55,steps:[
   {op:'resolve',now:0,activity:0,docked:false},{op:'resolve',now:11000,activity:0,docked:false},
   {op:'resolve',now:30000,activity:0,docked:true},{op:'resolve',now:60000,activity:0,docked:true},
   {op:'finish',now:60001,id:'wave'},{op:'resolve',now:80000,activity:0,docked:true}]},
  {actions:[actions[0]],edgeWeight:1,quiet:1000,oneShotMs:500,steps:[
   {op:'resolve',now:0,activity:0,docked:true},{op:'resolve',now:1000,activity:0,docked:true},
   {op:'resolve',now:1499,activity:0,docked:true},{op:'resolve',now:1500,activity:0,docked:true}]},
  {actions:[actions[2]],edgeWeight:0,quiet:1000,clipTimeoutMs:1300,steps:[
   {op:'resolve',now:0,activity:0},{op:'resolve',now:1000,activity:0},
   {op:'resolve',now:2299,activity:0},{op:'resolve',now:2300,activity:0},{op:'finish',now:2301,id:'wave',key:1}]}];
 const draws=[0,0.99,0.3,0.7,0.1,0.5];
 const results=scripts.map(script=>{let calls=0,docked=false;const rng=()=>draws[calls++%draws.length];
  const options={isEdgeDocked:()=>docked,edgePeekWeight:script.edgeWeight,oneShotMs:script.oneShotMs,clipTimeoutMs:script.clipTimeoutMs,...(script.quiet===undefined?{}:{quietPeriod:()=>script.quiet})};
  const cycle=createDockedIdleCycle(script.actions,rng,options);
  const rows=script.steps.map(step=>{if(step.docked!==undefined)docked=step.docked;let output=null;
   if(step.op==='resolve')output=cycle(step.now,step.activity??0,step.chatter??true,step.low??false,{routine:{slot:'morning',isNoonWindow:false},quotaTier:step.tier});
   else if(step.op==='cancel')output=cycle.cancelEdgePeek(step.now);
   else if(step.id !== undefined && 'key' in step)cycle.finish(step.id,step.now,step.key);else if(step.id !== undefined)cycle.finish(step.id,step.now);
   return {...step,output,calls,keys:['edge_peek','coffee','wave','quota_half'].map(id=>({id,key:cycle.clipKey(id)??null,video:cycle.isVideo(id)}))};});
  return {actions:script.actions,edgeWeight:script.edgeWeight,quiet:script.quiet??null,oneShotMs:script.oneShotMs??null,clipTimeoutMs:script.clipTimeoutMs??null,rows};});
 const output=JSON.stringify(results,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/docked-idle.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('docked idle vectors differ');console.log('docked idle vectors OK');}else{writeFileSync(dest,output);console.log('wrote docked idle vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
