import {expectPluginVersion, pluginPath} from './plugin-path.mjs';
// Node vectors for API-equivalent value summaries, pool cycle windows and family matching.
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=pluginPath();
expectPluginVersion(plugin);
const load=name=>import(pathToFileURL(join(plugin,'scripts',name)).href);
const api=await load('api-value.mjs'),{modelSlug}=await load('context-engine.mjs');
const models=['gemini-4-carbon','gemini-4-neon','gemini-4-hydrogen','gemini-3.1-flash-lite','claude-opus-4','claude-opus-4-6','claude-sonnet-4','claude-sonnet-4-5','claude-sonnet-4-6','claude-haiku-4-5','claude-opus-5-5','claude-sonnet-5-5'];
const suffixes=['','-tiered','-minimal','-low','-high','-xlow','-xhigh','-extra-low','-extra-high','-medium','-max','-none','-tiered-high','-tiered-extra-low','-tiered-tiered','-thinking','-low-high'];
/** @type {Record<string,unknown>[]} */ const usage=[
 {input_tokens:1000,cache_read_tokens:200000,cache_creation_input_tokens:3000,output_tokens:500},
 {input_tokens:7,cache_write_tokens:11},
 {input_tokens:7,cache_creation_input_tokens:null,cache_write_tokens:11},
 {input_tokens:7,cache_creation_input_tokens:0,cache_write_tokens:11},
 {output_tokens:123456789},{cache_read_tokens:999},
 {input_tokens:-1,cache_read_tokens:1.5,output_tokens:'3'},
 {input_tokens:0},{input_tokens:9007199254740991,output_tokens:9007199254740992},
];
/** @param {unknown} model @param {Record<string,unknown>} tokens @returns {Record<string,unknown>} */
const planner=(model,tokens)=>({type:'PLANNER_RESPONSE',model,...tokens});
/** @type {Record<string,unknown>[][]} */ const lists=[[],
 [{type:'USER_INPUT',input_tokens:5,model:'claude-opus-4'}],
 [planner('claude-opus-4',{input_tokens:0})],
 [planner('mystery-model',usage[0])],
 [planner(undefined,usage[0]),planner(7,usage[1])],
 [planner('mystery-model',usage[0]),planner('gemini-4-carbon-high',usage[1]),planner('gpt-oss-120b-medium',usage[4])],
 [planner('Claude Opus 4.6 (Thinking)',usage[0]),planner('claude-4.5-sonnet',usage[1]),planner(' Gemini 4 Neon (High) ',usage[5])],
];
for(const model of models)for(const suffix of suffixes)lists.push([planner(model+suffix,usage[0])]);
for(const tokens of usage)lists.push([planner('claude-sonnet-5-5',tokens),planner('gemini-4-hydrogen',tokens)]);
lists.push(models.flatMap((model,i)=>[planner(model,usage[i%usage.length]),planner(model+'-high',usage[0])]));
const summaries=[];
for(const steps of lists)for(const family of [null,'gemini','claude'])summaries.push({steps,family,result:api.summarizeApiValue(steps,modelSlug,family??undefined)});
const now=Date.parse('2026-12-20T00:00:00Z');const windows=[];
/** @type {unknown[]} */ const pools=[null,{},{resetTime:null},{resetTime:5},{resetTime:'garbage'},{resetTime:'2026-12-19T00:00:00Z'},{resetTime:'2026-12-20T00:00:00Z'},{resetTime:'2026-12-20T00:00:00.001Z'},{resetTime:'2026-12-22T12:30:00Z',name:'Pool'},{resetTime:'2026-12-22T12:30:00+09:00',name:null}];
for(const selection of [null,'gemini:weekly','gemini:5h','claude:weekly','claude:5h','gemini:daily','other:weekly','weekly'])for(const pool of pools)windows.push({selection,pool,now,result:api.poolCycleWindow(selection,pool,now)});
const families=[];
for(const model of ['gemini-4-neon','claude-opus-4','gpt-oss-120b','gemini','claude','x-gemini-4',''])for(const family of ['gemini','claude','auto',''])families.push({model,family,result:api.matchesPoolFamily(model,family)});
const output=JSON.stringify({summaries,windows,families})+'\n',dest=join(root,'crates/gc-engine/tests/vectors/api-value.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('api value vectors differ');console.log('api value vectors OK');}else{writeFileSync(dest,output);console.log('wrote api value vectors');}
