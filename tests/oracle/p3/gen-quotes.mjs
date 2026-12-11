// Differential vectors for quote merging and shared-RNG bag draws.
import {homedir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
import {mulberry32} from '../prng.mjs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const m=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quotes.mjs')).href);
const ids=['idle','coding','wave','other'];
const builtin={states:{idle:[' hello ','same','same','',4,'\ufeffBOM\ufeff','\u0085not-js-space\u0085','\ufeff'],coding:['code','same'],wave:null},upcomingActions:{wave:['pending']},ambient:['same','ambient',' z '],greetings:{morning:['morning','same']},pout:{mild:['no']}};
const custom={states:{idle:['hello','custom',' same '],coding:[]},ambient:['ambient','extra'],languages:{ja:{ambient:['extra']}}};
const localized={ja:{states:{idle:['日本語','same']},ambient:['休み']}};
const merged=m.mergeQuotes(ids,builtin,custom), mergedLocalized=m.mergeLocalizedQuotes(ids,builtin,localized,custom);
const draws=[];
for(const seed of [0,1,42,0xdeadbeef]) {
 const word=mulberry32(seed);let calls=0;
 const pick=m.createQuotePicker(merged,()=>{calls++;return word()/4294967296});
 const events=[];
 for(const id of ['idle','idle','coding','idle','greeting_morning','idle','wave','other','idle','idle','coding','greeting_morning','idle','idle','idle']) {
  const before=calls; const value=pick(id,true); events.push({id,value:value??null,calls:calls-before});
 }
 draws.push({seed,events});
}
const rawBook={states:{idle:[null,1,1,false,'',{},{}],coding:[null,0,'same'],other:[null]},ambient:[null,0,'same',{},{}],greetings:{morning:['same',null]}};
const rawDraws=[];
for(const seed of [0,1,42,0xdeadbeef]) {
 const word=mulberry32(seed);let calls=0;const pick=m.createQuotePicker(rawBook,()=>{calls++;return word()/4294967296});
 const events=[];for(const id of ['idle','coding','idle','other','idle','greeting_morning','coding','idle','idle','other','idle','idle','idle','coding','coding','coding']){const before=calls;const value=pick(id,true);events.push({id,value:value??null,calls:calls-before});}
 rawDraws.push({seed,events});
}
const oddPools=[];
for (const pool of ['abc','A😸B','',false,0,{},null]) for (const seed of [1,42]) {
 const word=mulberry32(seed);let calls=0;const book={states:{coding:pool},ambient:[]};const pick=m.createQuotePicker(book,()=>{calls++;return word()/4294967296});const events=[];
 for(let i=0;i<5;i++){const before=calls;try{events.push({value:pick('coding')??null,error:false,calls:calls-before});}catch{events.push({value:null,error:true,calls:calls-before});}}
 oddPools.push({book,seed,events});
}
const oddAmbient=[];
for (const ambient of [null,'xy',false,0,{}, {length:2}, {length:0}, {length:{toString:0}}]) for (const seed of [1,42]) {
 const word=mulberry32(seed);let calls=0;const book={states:{idle:['a']},ambient};const pick=m.createQuotePicker(book,()=>{calls++;return word()/4294967296});const events=[];
 for(let i=0;i<4;i++){const before=calls;try{events.push({value:pick('idle')??null,error:false,calls:calls-before});}catch{events.push({value:null,error:true,calls:calls-before});}}
 oddAmbient.push({book,seed,events});
}
// Engine reads raw plugin/custom JSON; falsy built-in books are replaced before merging.
const rawFiles=[null,false,0,'',true,1,'text',[],{}, {states:{idle:[null,' a ','a','\ufeff',3,{},'😸']},ambient:[' a ',false],greetings:[],pout:{}},{states:{idle:null},upcomingActions:{idle:['fallback']},ambient:{length:1}}, {states:['first','second'],ambient:['x']},{languages:{ja:{states:{idle:[' custom ','文']},ambient:['custom']}}}];
const rawMerges=[],rawLocalized=[];
for(const rawBuiltin of rawFiles)for(const customFile of rawFiles){
 const effective=rawBuiltin || {states:{},ambient:[]};
 rawMerges.push({builtin:effective,custom:customFile,result:m.mergeQuotes(ids,effective,customFile)});
 const localizedBooks={ja:effective,zh:{states:{idle:['文']}},'zh-TW':{states:{},ambient:[]}};
 rawLocalized.push({builtin:effective,localized:localizedBooks,custom:customFile,result:m.mergeLocalizedQuotes(ids,effective,localizedBooks,customFile)});
}
// The engine creates one fixed-book picker per language and recreates all pickers on reload.
const fileBooks={en:m.mergeQuotes(ids,{states:{idle:['idle']},ambient:['ambient'],greetings:{morning:[{text:'same'},{text:'same'},null,'hello']}},null),ja:m.mergeQuotes(ids,{states:{idle:['休み']},ambient:[],greetings:{morning:[{text:'same'},'おはよう',null]}},null)};
const filePickers=[];
for(const seed of [1,42,123456]){
 const word=mulberry32(seed);let calls=0;
 /** @type {Record<string, (id: string, allowAmbient: boolean) => unknown>} */ let picks={};
 const reset=()=>{picks={en:m.createQuotePicker(fileBooks.en,()=>{calls++;return word()/4294967296}),ja:m.createQuotePicker(fileBooks.ja,()=>{calls++;return word()/4294967296})};};
 reset();const events=[];
 /** @type {Array<[string,string,boolean]>} */ const steps=[['en','greeting_morning',false],['en','greeting_morning',false],['ja','greeting_morning',false],['en','idle',false],['ja','greeting_morning',false],['en','greeting_morning',false],['en','greeting_morning',true],['ja','greeting_morning',false],['en','greeting_morning',false]];
 for(const [language,id,reload] of steps){
  if(reload)reset();const before=calls;const value=picks[language](id,true);events.push({language,id,reload,value:value??null,calls:calls-before});
 }
 filePickers.push({seed,events});
}
const output=JSON.stringify({ids,builtin,custom,localized,merged,mergedLocalized,draws,rawBook,rawDraws,oddPools,oddAmbient,rawMerges,rawLocalized,fileBooks,filePickers},null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/quotes.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quote vectors differ');console.log('quote vectors OK');}else{writeFileSync(dest,output);console.log('wrote quote vectors');}
