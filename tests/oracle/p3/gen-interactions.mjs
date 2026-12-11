// Scripted sleep-tap and toy-play vectors from the pinned plugin.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;
if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR must point to the pinned plugin');
const {createSleepTaps,createToyPlay}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/interactions.mjs')).href);
const sleepSteps=[{now:0},{now:400},{now:800},{now:1201},{now:1100},{now:1200},{now:1500},{reset:true},{now:1501}];
const sleep=createSleepTaps();const taps=sleepSteps.map(step=>({ ...step,output:step.reset?(sleep.reset(),null):sleep.tap(step.now)}));
const steps=[
 {op:'approach',state:'idle',now:0}, {op:'select',kind:'feather'},
 {op:'approach',state:'coding',now:0}, {op:'approach',state:'idle',now:0},
 {op:'approach',state:'idle',now:4000}, {op:'finish',token:'toy:99',now:4100},
 {op:'finish',token:'toy:1',now:4200}, {op:'approach',state:'idle',now:7399},
 {op:'approach',state:'idle',now:7400}, {op:'resolve',state:'idle',now:12900},
 {op:'approach',state:'idle',now:13000,manual:true,language:'ja'},
 {op:'select',kind:'invalid'}, {op:'select',kind:'yarn'},
 {op:'approach',state:'idle',now:14000,language:'zh'}, {op:'resolve',state:'coding',now:14001},
 {op:'approach',state:'idle',now:20799}, {op:'approach',state:'idle',now:20800,language:'zh-TW'},
 {op:'finish',token:'toy:4',now:21000}, {op:'approach',state:'idle',now:27600,language:'zh-TW'},
 {op:'select',kind:null}, {op:'resolve',state:'idle',now:30000}, {op:'finish',now:30000},
 {op:'select',kind:'feather'}, {op:'approach',state:'idle',now:40000,language:'unknown'}
];
let calls=0;const draws=[0,0.99,0.4,0.7];const toy=createToyPlay(()=>draws[(calls++)%draws.length]);
const toys=steps.map(step=>{
 let output=null;
 if(step.op==='select')toy.select(step.kind);
 else if(step.op==='approach')output=toy.approach(step.state,step.now,step.manual,step.language);
 else if(step.op==='finish')output=toy.finish(step.token,step.now);
 else output=toy.resolve(step.state,step.now)??null;
 return {...step,output,selectedKind:toy.kind,burst:toy.burst,activeToken:toy.playbackToken??null,calls};
});
const output=JSON.stringify({taps,toys},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/interactions.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('interactions vectors differ');console.log('interactions vectors OK');}else{writeFileSync(dest,output);console.log('wrote interactions vectors');}
