// Scripted vectors for upstream idle controllers.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;
if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR must point to the pinned plugin');
const idle=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/idle.mjs')).href);
const routine=await import(pathToFileURL(join(plugin,'scripts/routine.mjs')).href);
process.env.TZ='UTC';
const available=['bedtime_blanket','morning_stretch','wake_peek'];
const steps=[
 {state:'idle',eligible:true,work:false,now:1704096000000,available},
 {state:'sleeping',eligible:true,work:false,now:1704096000000,available},
 {state:'sleeping',eligible:true,work:false,now:1704096000000,available},
 {state:'idle',eligible:true,work:false,now:1704096000000,available},
 {state:'sleeping',eligible:true,work:true,now:1704096000000,available},
 {state:'idle',eligible:false,work:false,now:1704096000000,available},
 {state:'sleeping',eligible:true,work:false,now:1704096000000,available},
 {state:'idle',eligible:true,work:false,now:1704142800000,available:['wake_peek']},
 {state:'sleeping',eligible:true,work:false,now:1704142800000,available:[]},
 {state:'idle',eligible:true,work:false,now:1704142800000,available:[]},
];
const edges=idle.createSleepEdges();const rows=steps.map(step=>({...step,output:edges(step.state,{eligible:step.eligible,routine:routine.evaluateRoutine(new Date(step.now)),hasActiveWork:step.work,availableActionIds:new Set(step.available)})}));
const output=JSON.stringify({rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/idle.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('idle vectors differ');console.log('idle vectors OK');}else{writeFileSync(dest,output);console.log('wrote idle vectors');}
