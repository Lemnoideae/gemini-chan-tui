// Differential scripts for the Korean pet/poke wrapper and shared RNG.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
import {mulberry32} from '../prng.mjs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const m=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
const koQuotes={pout:{idle:['{name:아/야} idle 1','{name:아/야} idle 2'],work:['work'],other:['same','same']},workPoke:{coding:['{name} code 1','{name} code 2'],thinking:'think',default:['fallback 1','fallback 2']}};
const inputs=[
 {state:'idle',language:'ko',result:null},
 {state:'idle',language:'en',result:{id:'pout_turn',reason:'idle',text:'original'}},
 ...Array.from({length:5},()=>({state:'idle',language:'ko',result:{id:'pout_turn',reason:'idle',text:'original'}})),
 {state:'idle',language:'ko',result:{id:'pout_turn',reason:'work'}},
 ...Array.from({length:3},()=>({state:'idle',language:'ko',result:{id:'pout_turn',reason:'other'}})),
 {state:'idle',language:'ko',result:{id:'pout_turn',reason:'unknown'}},
 ...Array.from({length:4},()=>({state:'coding',language:'ko',result:{id:'sweat',text:'original'}})),
 {state:'thinking',language:'ko',result:{id:'sweat',text:'original'}},
 {state:'other',language:'ko',result:{id:'sweat',text:'original'}},
 {state:'coding',language:'ko',result:{id:'sweat'}},
 {state:'idle',language:'ja',result:{id:'wave',text:'original'}}
];
const scripts=[];
for(const seed of [1,42,123456]) {
 const word=mulberry32(seed);let calls=0,innerLang='';
 /** @type {{id: string, reason?: string, text?: string} | null} */ let current=null;
 const inner={
  /** @param {string} _state @param {number} _now @param {string} lang */
  react(_state,_now,lang){innerLang=lang;return current===null?null:structuredClone(current);}
 };
 const wrapper=m.wrapPetPokes(inner,koQuotes,()=> '민수',()=>{calls++;return word()/4294967296;});
 const rows=[];for(const input of inputs){current=input.result;const before=calls;const result=wrapper.react(input.state,1700000000000,input.language,new Set());rows.push({...input,innerLang,calls:calls-before,output:result});}
 scripts.push({seed,rows});
}
const output=JSON.stringify({koQuotes,scripts},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/pet-localizer.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('pet localizer vectors differ');console.log('pet localizer vectors OK');}else{writeFileSync(dest,output);console.log('wrote pet localizer vectors');}
