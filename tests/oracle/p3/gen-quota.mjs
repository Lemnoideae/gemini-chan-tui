// Pinned upstream quota vectors.
import {homedir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const m=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota.mjs')).href);
const ids=['gemini:weekly','gemini:5h','claude:weekly','claude:5h','bogus'];
const quotas=[null,{available:false,windows:{}},{available:true,windows:[]},{available:true,windows:{}},...[-1,0,0.05,0.1,0.2499,0.25,0.5,0.5001,0.9,1,2,'0.5'].map(fraction=>({available:true,windows:{geminiWeekly:{fraction,resetTime:'2024-01-01T00:00:00.000Z'},claude5h:{fraction}}}))];
const rows=[];
for(const quota of quotas)for(const id of ids)rows.push({quota,id,selection:m.isQuotaSelection(id),pool:m.quotaPool(quota,id)??null,tier:m.boundQuotaTier(quota,id)});
const fresh=[];for(const quota of quotas)for(const age of [-1,0,1199999,1200000])fresh.push({quota,age,result:m.freshQuota(quota,10000000-age,10000000)});
const signals=[];for(const previous of quotas)for(const current of quotas)signals.push({previous,current,result:m.quotaSignals(previous,current)});
const dates=['1970-01-01T00:00:00Z','2024-01-01T00:00:00Z','2024-01-02T00:00:00Z','garbage','+275760-09-13T00:00:00.000Z'];
const parsedDates=Object.fromEntries(dates.map(s=>[s,Number.isFinite(Date.parse(s))?Date.parse(s):null]));
/** @type {unknown[]} */ const payloads=[null,{status:'FAIL'}];
for (const reset_time of dates) for (const remaining_fraction of [0,0.1,0.4,1,-1,2,'0.5']) {
 const buckets=[{id:'gemini-weekly',remaining_fraction,reset_time},{id:'gemini-weekly',remaining_fraction,reset_time:'2024-01-02T00:00:00Z'},{id:'3p-5h',remaining_fraction:0.75,disabled:true}];
 payloads.push({status:'SUCCESS',command:{name:'usage',data:{groups:[{buckets}]}}});
}
const parses=payloads.map(payload=>({payload,result:m.parseQuota(payload)}));
// Exercise the real Rust parser through parseQuota, rather than the canned date map.
process.env.TZ='UTC';
const endToEnd=[];
for(const reset_time of ['2024-01-01T00:00:00Z','2024-01-01','2024-1-1','01/02/2024','02 Jan 2024 12:00 GMT','1/1/2024 UT+08:00','1/1/2024 EST+0900','1/1/2024 12:00Z+0900','Jan 2 2024 3:04 PM','2024-01-01T00:00:00.000000000123456789Z','2024-01-01T24:00:00.0000001Z','1/1/2024 24:00:00.0000001Z','garbage','0',null,0,{},['2024-01-01']]) {
 const payload={status:'SUCCESS',command:{name:'usage',data:{groups:[{buckets:[{id:'gemini-weekly',remaining_fraction:0.5,reset_time}]}]}}};
 endToEnd.push({payload,result:m.parseQuota(payload)});
}
const zoned=[];
for(const zone of ['UTC','America/New_York','Asia/Seoul','Europe/Berlin']) {
 process.env.TZ=zone;
 for(const reset_time of ['2024-01-01','2024-01-01T00:00:00','2024-03-10T02:30:00','2024-11-03T01:30:00','01/02/2024 03:04:05']) {
  const payload={status:'SUCCESS',command:{name:'usage',data:{groups:[{buckets:[{id:'gemini-weekly',remaining_fraction:0.5,reset_time}]}]}}};
  zoned.push({zone,payload,result:m.parseQuota(payload)});
 }
}
const output=JSON.stringify({rows,fresh,signals,parses,parsedDates,endToEnd,zoned},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/quota.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quota vectors differ');console.log('quota vectors OK');}else{writeFileSync(dest,output);console.log('wrote quota vectors');}
