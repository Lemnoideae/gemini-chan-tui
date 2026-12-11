// Node vectors for quota percentage and already-parsed countdown boundaries.
import {homedir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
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
/** @type {unknown[]} */ const endInputs=['2024-01-01T00:00:00Z','2024-1-1','01/02/2024','02 Jan 2024 12:00 GMT','Jan 2 2024 3:04 PM','garbage','0',null,0,true,{},['2024-01-01'],{toString:0}];
const endToEnd=[];for(const input of endInputs)for(const lang of ['en','zh','ja','ko']){try{endToEnd.push({input,lang,result:m.formatCountdown(input,now,lang),error:false});}catch{endToEnd.push({input,lang,result:null,error:true});}}
const output=JSON.stringify({percentages,percentValues,countdowns,conversions,parsed,endToEnd},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/quota-format.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quota format vectors differ');console.log('quota format vectors OK');}else{writeFileSync(dest,output);console.log('wrote quota format vectors');}
