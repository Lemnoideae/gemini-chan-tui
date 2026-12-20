import {pluginPath} from './plugin-path.mjs';
// Stateful idle-cycle vectors, including shared random draw counts.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=pluginPath();
const {createIdleCycle}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/idle.mjs')).href);
const actions=[{id:'coffee',idleAmbient:true},{id:'wave',idleAmbient:true,video:'wave.mp4'},{id:'spin',idleAmbient:true,oneShot:true},{id:'edge_peek',idleAmbient:true},{id:'quota_half',idleAmbient:true,oneShot:true},{id:'low_quota',idleAmbient:true,oneShot:true},{id:'ignored'}];
const steps=[
 {op:'resolve',now:0,activity:0}, {op:'resolve',now:5999,activity:0},
 {op:'resolve',now:11000,activity:0}, {op:'resolve',now:12000,activity:0},
 {op:'resolve',now:30000,activity:0}, {op:'finish',now:30001,id:'wave',key:1},
 {op:'resolve',now:45000,activity:0}, {op:'finish-current',now:45001,id:'spin'},
 {op:'resolve',now:60000,activity:0,tier:'low'}, {op:'resolve',now:71000,activity:0,tier:'critical'},
 {op:'resolve',now:82000,activity:0,tier:'empty'}, {op:'resolve',now:93000,activity:0,tier:'half'},
 {op:'resolve',now:110000,activity:0,tier:'low'}, {op:'resolve',now:130000,activity:0,tier:'low'}, {op:'resolve',now:150000,activity:0,tier:'low'},
 {op:'resolve',now:300000,activity:0,tier:'low'}, {op:'resolve',now:310000,activity:310000,chatter:false},
 {op:'set',actions:[{id:'edge_peek',idleAmbient:true}]},
 {op:'resolve',now:320000,activity:310000}, {op:'resolve',now:340000,activity:310000},
 {op:'set',actions:[{id:'spin',idleAmbient:true,oneShot:true}]},
 {op:'resolve',now:360000,activity:310000}, {op:'finish-current',now:360001,id:'spin'},
 {op:'resolve',now:380000,activity:310000}, {op:'finish',now:380001,id:'spin',key:1},
 {op:'set',actions:[]}, {op:'resolve',now:390000,activity:310000}
];
let calls=0;const draws=[0,0.99,0.3,0.7,0.1,0.5];const rng=()=>draws[(calls++)%draws.length];
const cycle=createIdleCycle(actions,rng);
const routine={slot:'morning',isNoonWindow:false};
const rows=steps.map(step=>{
 let output=null;
 if(step.op==='resolve')output=cycle(step.now,step.activity,step.chatter??true,{routine,quotaTier:step.tier});
 else if(step.op==='set')cycle.setActions(step.actions);
 else if(step.op==='finish-current')cycle.finish(step.id,step.now);
 else cycle.finish(step.id,step.now,step.key);
 return {...step,output,calls,keys:['coffee','wave','spin','quota_half','low_quota'].map(id=>({id,key:cycle.clipKey(id)??null,video:cycle.isVideo(id)}))};
});
const output=JSON.stringify({actions,rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/idle-cycle.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('idle cycle vectors differ');console.log('idle cycle vectors OK');}else{writeFileSync(dest,output);console.log('wrote idle cycle vectors');}
