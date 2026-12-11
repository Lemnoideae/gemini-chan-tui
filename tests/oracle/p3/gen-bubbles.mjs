// Stateful event bubble and daily greeting vectors.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {createDailyGreeting,createEventBubbles}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/interactions.mjs')).href);
const steps=[
 {now:-4,state:'idle',scene:'morning',date:'2026-01-01',eligible:false},
 {now:-3,state:'idle',scene:'morning',date:'2026-01-01',auto:false},
 {now:-2,state:'idle',scene:'morning',date:'2026-01-01',work:true},
 {now:-1,state:'idle',scene:'morning',date:'2026-01-01',recovering:true},
 {now:0,state:'idle',scene:'morning',date:'2026-01-01',activity:0},
 {now:100,state:'idle',scene:'morning',date:'2026-01-01',activity:0},
 {now:200,state:'coding',turn:'t1'}, {now:201,state:'coding',turn:'t1'},
 {now:202,state:'done',event:'e1'}, {now:203,state:'done',event:'e1'},
 {now:204,state:'done',event:'e2',events:[{id:'done',eventId:'explicit',turnId:'t2',until:300}]},
 {now:205,state:'done',event:'e2',events:[{id:'done',eventId:'explicit',turnId:'t2',until:300}]},
 {now:206,state:'idle',low:true,tier:'normal',label:'A',ready:false},
 {now:207,state:'idle',low:true,tier:'half',label:'B',half:true,ready:false},
 {now:208,state:'idle',low:true,tier:'half',label:'B',half:true},
 {now:209,state:'idle',low:true,tier:'half'},
 {now:210,state:'idle',low:true,alert:'Warning',enabled:false},
 {now:211,state:'idle',low:true,alert:'Warning'},
 {now:30211,state:'idle',low:true,alert:'Warning'},
 {now:30212,state:'idle',low:false,scene:'late_night',date:'2026-01-01'},
 {now:30213,state:'idle',low:false,scene:'morning',date:'2026-01-02'},
 {now:30214,state:'idle',low:false,scene:'morning',date:'2026-01-03',deny:true},
 {now:30215,state:'idle',low:false,scene:'morning',date:'2026-01-03'},
 {now:30216,state:'idle',low:false,scene:'morning',date:'2026-01-01'},
 {now:31000,state:'idle',activity:31000,quiet:false}, {now:200000,state:'idle',activity:31000,quiet:false},
 {now:200001,state:'idle',activity:31000,quiet:false}, {now:200002,state:'idle',activity:31000,eligible:false},
 {now:200003,state:'error',event:'e3',ready:false}, {now:212003,state:'idle'},
];
let calls=0;const draws=[0.5,0.1,0.9];const rng=()=>draws[(calls++)%draws.length];
let deny=false;
/** @type {Array<{date:string,scene:string}>} */ const claims=[];
const greet=createDailyGreeting((/** @type {string} */ date,/** @type {string} */ scene)=>{claims.push({date,scene});return !deny;});const bubbles=createEventBubbles(rng,greet);
const rows=steps.map(step=>{
 deny=step.deny??false;const before=claims.length;
 const context={state:step.state,eventId:step.event,turnId:step.turn,bubbleEvents:step.events??[],quotaAlert:step.alert,quotaLow:step.low,quotaLabel:step.label,quotaTier:step.tier,availableActionIds:new Set(step.half?['quota_half']:[]),activityAt:step.activity,idleEligible:step.eligible??true,routine:step.scene?{greetingScene:step.scene,greetingDateKey:step.date}:undefined,autoMode:step.auto??true,work:step.work??false,recovering:step.recovering??false};
 const output=bubbles(context,step.now,step.quiet??true,{enabled:step.enabled??true,ready:step.ready??true});
 return {...step,output,calls,claims:claims.slice(before)};
});
const output=JSON.stringify({rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/bubbles.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('bubble vectors differ');console.log('bubble vectors OK');}else{writeFileSync(dest,output);console.log('wrote bubble vectors');}
