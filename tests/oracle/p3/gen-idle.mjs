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
const clipSteps=[
 {op:'resolve',now:0,key:'a',label:'A'}, {op:'resolve',now:1,key:'b',label:'B'},
 {op:'finish',now:2,token:99}, {op:'resolve',now:3,key:'a',label:'A',interrupt:true},
 {op:'resolve',now:4,key:'b',label:'B',ready:false}, {op:'resolve',now:5,key:'b',label:'B'},
 {op:'finish',now:6,token:1}, {op:'expire',now:12004}, {op:'expire',now:12005},
 {op:'resolve',now:12006,key:'c',label:'C'}, {op:'resolve',now:12007,key:'d',label:'D',interrupt:true},
 {op:'cancel',now:12008}, {op:'cancel',now:12009}, {op:'resolve',now:13000,key:'e',label:'E'},
 {op:'resolve',now:25000,key:'e',label:'E'}, {op:'resolve',now:25001,key:'f',label:'F'}
];
const clip=idle.createClipPlayback();const clips=[];
/** @type {Array<{label:string|undefined,now:number}>} */ let completions=[];
for(const step of clipSteps) {
 let output=null; completions=[];
 if(step.op==='resolve') {
  const candidate={key:step.key,label:step.label,complete:/** @param {number} now */ now=>completions.push({label:step.label,now})};
  const result=clip.resolve(candidate,step.now,{interrupt:step.interrupt??false,ready:step.ready??true});
  output=result?{key:result.key,label:result.label,token:result.token,deadline:result.deadline}:null;
 } else if(step.op==='finish') output=clip.finish(step.token,step.now);
 else if(step.op==='cancel') output=clip.cancel(step.now);
 else clip.expire(step.now);
 const a=clip.active;const active=a?{key:a.key,label:a.label,token:a.token,deadline:a.deadline}:null;
 clips.push({...step,output,active,completions});
}
const hookSteps=[
 {op:'resolve',now:0,hook:null}, {op:'resolve',now:0,hook:{state:'coding',until:500,eventId:'bad',updatedAt:0}},
 {op:'resolve',now:1,hook:{state:'wave',until:100,eventId:'a',updatedAt:1}},
 {op:'resolve',now:2,hook:{state:'wave',until:100,eventId:'a',updatedAt:1}},
 {op:'finish',token:'missing'}, {op:'finish',token:'a'},
 {op:'resolve',now:3,hook:{state:'wave',until:100,eventId:'a',updatedAt:1}},
 {op:'resolve',now:4,hook:{state:'spin',until:200,eventId:'b',updatedAt:4}},
 {op:'finish',token:'a'}, {op:'finish',token:'b'},
 {op:'resolve',now:5,hook:{state:'spin',until:200,eventId:'b',updatedAt:4}},
 {op:'resolve',now:100,hook:{state:'wave',until:101,eventId:'a',updatedAt:1}},
 {op:'resolve',now:101,hook:{state:'wave',until:101,eventId:'a',updatedAt:1}},
 {op:'resolve',now:102,hook:{state:'done',until:300,updatedAt:42}},
 {op:'finish',token:'done:42'}, {op:'resolve',now:103,hook:{state:'done',until:300,updatedAt:42}},
 {op:'resolve',now:104,hook:{state:'proud',until:150}},
 {op:'resolve',now:150,hook:{state:'proud',until:150}}, {op:'finish',token:'proud:undefined'}
];
const hookController=idle.createHookOneShots();
const hooks=hookSteps.map(step=>{let output=null;if(step.op==='finish')hookController.finish(step.token);else output=hookController.resolve(step.hook,step.now);return {...step,output};});
const output=JSON.stringify({rows,clips,hooks},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/idle.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('idle vectors differ');console.log('idle vectors OK');}else{writeFileSync(dest,output);console.log('wrote idle vectors');}
