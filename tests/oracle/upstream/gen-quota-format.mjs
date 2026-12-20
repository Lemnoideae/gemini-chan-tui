import {expectPluginVersion, pluginPath} from './plugin-path.mjs';
// Node vectors for quota percentage and already-parsed countdown boundaries.
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=pluginPath();
expectPluginVersion(plugin);
const m=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota-format.mjs')).href);
process.env.TZ='UTC';
const percentages=[-2,-1,-0.005,0,0.0049,0.005,0.125,0.4999,0.5,0.9999,1,2].map(value=>({value,result:m.formatPercent(value)}));
/** @type {unknown[]} */ const strange=[null,true,false,'0.5','',[],[0.5],{}, {toString:0}];
const percentValues=strange.map(value=>{try{return {value,result:m.formatPercent(value),error:false};}catch{return {value,result:null,error:true};}});
const now=1700000000000;const countdowns=[];
for(const lang of ['en','zh','zh-TW','ja'])for(const remaining of [-1,0,1,59999,60000,3599999,3600000,86399999,86400000,90060000]){const target=now+remaining;countdowns.push({lang,target,now,result:m.formatCountdown(new Date(target).toISOString(),now,lang)});}
/** @type {unknown[]} */ const inputs=[null,'garbage','2024-01-01T00:00:00Z','2023-01-01T00:00:00Z',0,['2024-01-01T00:00:00Z'],{}, {toString:0}];
/** @type {Record<string,number|null>} */ const conversions={};const parsed=[];
for(const input of inputs) for(const lang of ['en','zh','ko']) {
 try {const text=String(input),value=Date.parse(text);conversions[text]=Number.isFinite(value)?value:null;parsed.push({input,lang,result:m.formatCountdown(input,now,lang),error:false});}
 catch {parsed.push({input,lang,result:null,error:true});}
}
/** @type {unknown[]} */ const endInputs=['2024-01-01T00:00:00Z','2026-12-15T11:43:07Z','garbage',null,true,{},['2024-01-01'],{toString:0}];
const endToEnd=[];for(const input of endInputs)for(const lang of ['en','zh','ja','ko']){try{endToEnd.push({input,lang,result:m.formatCountdown(input,now,lang),error:false});}catch{endToEnd.push({input,lang,result:null,error:true});}}
const meters=[],copies=[];const zero=Date.parse('2026-12-14T00:00:00Z');
const nows=[zero-1,zero,zero+43200000,zero+5*86400000,zero+6*86400000+86399999];
const resets=['2026-12-13T00:00:00Z','2026-12-14T00:00:00Z','2026-12-16T11:59:00Z','2026-12-16T12:00:00Z','2026-12-18T23:00:00Z','2026-12-21T00:00:00Z','2026-12-28T12:00:00Z','garbage',null];
/** @type {Record<string,unknown>[]} */ const configs=[{},{weeklyQuotaSegmentMode:'off'},{weeklyQuotaSegmentMode:'bogus'},{weeklyQuotaSegmentMode:null},{weeklyQuotaSegmentsEnabled:false},{weeklyQuotaSegments:7},{weeklyQuotaDays:[1,2,3,4,5]},{weeklyQuotaDays:[0,6]},{weeklyQuotaDays:[]},{weeklyQuotaDays:[1,7]},{weeklyQuotaDays:[1.5]},{weeklyQuotaDays:'1'},{weeklyQuotaDays:[5,1,1,3]},
 ...[1,2,10,11,25,6.9,'8',null].map(weeklyQuotaSegments=>({weeklyQuotaSegmentMode:'custom',weeklyQuotaSegments})),{weeklyQuotaSegments:5}];
const add=(pool,config,now)=>meters.push({pool,config,now,result:m.weeklyQuotaMeter(pool,config,now)});
// Every reset boundary at every clock position, then every config at the two days that differ.
for(const now of nows)for(const resetTime of resets)add({id:'gemini:weekly',fraction:0.5,resetTime},{},now);
for(const config of configs)for(const now of [nows[1],nows[3]])for(const resetTime of [resets[3],resets[6]])add({id:'gemini:weekly',fraction:0.5,resetTime},config,now);
for(const id of ['claude:weekly','gemini:5h'])for(const config of [{},{weeklyQuotaSegmentMode:'custom'}])add({id,fraction:0.5,resetTime:resets[6]},config,zero);
for(const fraction of [0,0.285,0.42857,0.575,1,null])add({id:'gemini:weekly',fraction,resetTime:resets[6]},{},zero);
for(const lang of ['en','zh','ja','zh-TW'])for(const [expected,futureActiveDays] of [[null,null],[0,0],[1/7,1],[3/7,3]])for(const pace of [null,1,-37]){
 const meter={expected,pace,futureActiveDays};copies.push({lang,meter,result:m.quotaMeterCopy(meter,lang)});
}
const output=JSON.stringify({percentages,percentValues,countdowns,conversions,parsed,endToEnd,meters,copies},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/quota-format.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quota format vectors differ');console.log('quota format vectors OK');}else{writeFileSync(dest,output);console.log('wrote quota format vectors');}
