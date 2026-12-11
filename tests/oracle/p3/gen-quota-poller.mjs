// Deterministic deferred-promise vectors for quota poller lifecycle.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {createQuotaPoller}=await import(pathToFileURL(join(root,'src/quota-poller.mjs')).href);
const {freshQuota}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota.mjs')).href);
const cases=[
 {enabled:true,fetcher:true,steps:[
  {op:'start',now:0},{op:'start',now:0},{op:'refresh',now:1},{op:'current',now:2},
  {op:'complete',now:100,value:{available:true,windows:{gemini5h:{fraction:0.7,resetTime:null}}}},
  {op:'current',now:900099},{op:'current',now:900100},{op:'refresh',now:900101},
  {op:'reject',now:900102},{op:'current',now:1200099},{op:'current',now:1200100},
  {op:'refresh',now:1200101},{op:'complete',now:1200102,value:{available:false,windows:{}}},
  {op:'refresh',now:1200103},{op:'dispose',now:1200104},{op:'complete',now:1200105,value:{available:true,windows:{geminiWeekly:{fraction:0.2,resetTime:null}}}},
  {op:'refresh',now:1200106},{op:'start',now:1200107}
 ]},
 {enabled:false,fetcher:true,steps:[{op:'start',now:0},{op:'refresh',now:1},{op:'complete',now:2,value:{available:true,windows:{}}},{op:'dispose',now:3}]},
 {enabled:true,fetcher:false,steps:[{op:'start',now:0},{op:'refresh',now:1},{op:'dispose',now:2}]}
];
const scripts=[];
for(const c of cases) {
 let now=0,fetches=0,updates=0;
 /** @type {Array<{resolve:(v:any)=>void,reject:(e:Error)=>void}>} */ const pending=[];
 const poller=createQuotaPoller({enabled:c.enabled,fetchQuota:c.fetcher?()=>{fetches++;return new Promise((resolve,reject)=>pending.push({resolve,reject}));}:null,freshQuota,clock:()=>now,onUpdate:()=>updates++});
 const rows=[];
 for(const step of c.steps) {
  now=step.now;const before=fetches;
  if(step.op==='start')poller.start();else if(step.op==='refresh')void poller.refresh();else if(step.op==='dispose')poller.dispose();
  else if(step.op==='complete'||step.op==='reject') {const p=pending.shift();if(!p)throw new Error('missing pending');if(step.op==='reject')p.reject(new Error('offline'));else p.resolve(step.value);await Promise.resolve();await Promise.resolve();}
  rows.push({...step,started:fetches>before,current:poller.getCurrent(now),refreshing:poller.isRefreshing,fetches,updates});
 }
 poller.dispose();scripts.push({enabled:c.enabled,fetcher:c.fetcher,rows});
}
const output=JSON.stringify({scripts},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/quota-poller.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quota poller vectors differ');console.log('quota poller vectors OK');}else{writeFileSync(dest,output);console.log('wrote quota poller vectors');}
