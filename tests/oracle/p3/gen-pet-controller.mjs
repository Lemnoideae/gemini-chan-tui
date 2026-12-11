// Differential script for the actual pet controller wrapped in Korean localization.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
import {mulberry32} from '../prng.mjs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;
if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR must point to the pinned plugin');
const {createPetPokes}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/interactions.mjs')).href);
const {wrapPetPokes}=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
const quotes={pout:{work:['work one','work two'],idle:['idle one','idle two']},workPoke:{coding:['code one','code two'],default:['busy one','busy two']}};
const steps=[
 {op:'react',state:'idle',now:0,language:'ko',nuzzle:true},
 {op:'react',state:'idle',now:500,language:'ko',nuzzle:true},
 {op:'react',state:'idle',now:1000,language:'ko',nuzzle:true},
 {op:'react',state:'idle',now:1500,language:'ko',nuzzle:true},
 {op:'react',state:'idle',now:2000,language:'ko',nuzzle:true},
 {op:'react',state:'idle',now:2100,language:'ko',nuzzle:true},
 {op:'finish',token:'poke:1',state:'idle',now:2200}, {op:'finish',token:'poke:2',state:'idle',now:2300},
 {op:'react',state:'coding',now:2400,language:'ko',nuzzle:true},
 {op:'react',state:'coding',now:2500,language:'ko',nuzzle:true},
 {op:'react',state:'coding',now:2600,language:'ko',nuzzle:true},
 {op:'react',state:'coding',now:9000,language:'ja',nuzzle:true},
 {op:'reset',state:'coding',now:9001}, {op:'react',state:'holo_panels',now:9002,language:'zh-TW',nuzzle:false},
 {op:'react',state:'idle',now:10000,language:'en',nuzzle:false},
 {op:'react',state:'idle',now:16001,language:'en',nuzzle:true},
 {op:'resolve',state:'idle',now:22000}
];
const scripts=[];
for(const seed of [1,42,123456]) {
 const word=mulberry32(seed);let calls=0;const random=()=>{calls++;return word()/4294967296;};
 const controller=wrapPetPokes(createPetPokes(random),quotes,()=>'',random);
 const rows=steps.map(step=>{
  let output=null;
  if(step.op==='react')output=controller.react(step.state,step.now,step.language,new Set(step.nuzzle?['pet_nuzzle']:[]));
  else if(step.op==='finish')output=controller.finish(step.token);
  else if(step.op==='reset')controller.reset();
  else output=controller.resolve(step.state,step.now)??null;
  const active=controller.resolve(step.state,step.now)??null;
  return {...step,output,active,calls};
 });
 scripts.push({seed,rows});
}
const output=JSON.stringify({quotes,scripts},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/pet-controller.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('pet controller vectors differ');console.log('pet controller vectors OK');}else{writeFileSync(dest,output);console.log('wrote pet controller vectors');}
