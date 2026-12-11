// Source-precedence vectors from the private resolver and real plugin helpers.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-resolve-quota-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');process.env.TZ='UTC';
try {
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name @param {string} ending */
 function body(name,ending='\n}') {const start=source.indexOf(`function ${name}(`);const end=source.indexOf(ending,start);if(start<0||end<0)throw new Error(`missing ${name}`);return source.slice(start,end+ending.length);}
 const start=source.indexOf('const TELEMETRY_BUCKET_TO_ID ='),end=source.indexOf(']);',start);if(start<0||end<0)throw new Error('missing buckets');
 const code=`${source.slice(start,end+3)}\n${body('selectQuotaPool')}\n${body('parsePluginQuota')}\n${body('parseTelemetryQuota')}\n${body('resolveQuotaInfo','\n  }')}\nresolveQuotaInfo`;
 const {formatCountdown}=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
 const {quotaEntries,quotaPool,freshQuota,quotaRefreshIntervalMs}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota.mjs')).href);
 const now=1700000000000,good={available:true,windows:{geminiWeekly:{fraction:0.2,resetTime:null}}},alternate={available:true,windows:{claude5h:{fraction:0.8,resetTime:null}}};
 const tele={updatedAt:now-500,quota:{'gemini-5h':{remaining_fraction:0.3,reset_in_seconds:60}}};
 const empty={quota:null,quotaUpdatedAt:null,stale:false};
 const cases=[
  {now,agy:{quota:good,quotaUpdatedAt:now-100,stale:false},snapshot:{quota:alternate,quotaUpdatedAt:now-50},telemetry:tele,selection:null},
  {now,agy:{quota:good,quotaUpdatedAt:now-1000000,stale:true},snapshot:{quota:alternate,quotaUpdatedAt:now-50},telemetry:tele,selection:'gemini:weekly'},
  {now,agy:empty,snapshot:{quota:alternate,quotaUpdatedAt:now-900000},telemetry:tele,selection:'claude:5h'},
  {now,agy:empty,snapshot:{quota:alternate,quotaUpdatedAt:now-1200000},telemetry:tele,selection:null},
  {now,agy:{quota:{available:true,windows:{bad:{fraction:0.1}}},quotaUpdatedAt:now,stale:false},snapshot:{quota:alternate,quotaUpdatedAt:now-1},telemetry:tele,selection:null},
  {now,agy:empty,snapshot:{quota:alternate,quotaUpdatedAt:now+1},telemetry:tele,selection:null},
  {now,agy:empty,snapshot:{quota:alternate},telemetry:tele,selection:null},
  {now:1000,agy:empty,snapshot:{quota:alternate},telemetry:null,selection:null},
  {now,agy:empty,snapshot:null,telemetry:tele,selection:'gemini:5h'},
  {now,agy:empty,snapshot:null,telemetry:null,selection:'none'},
  {now,agy:empty,snapshot:null,telemetry:{updatedAt:now,quota:{x:{remaining_fraction:0.2,reset_in_seconds:1e20}}},selection:null}
 ];
 const rows=cases.map(item=>{
  const env={quotaPoller:{getCurrent:()=>item.agy},config:{language:'en',quotaSelection:item.selection},quotaSnapshot:item.snapshot,telemetry:item.telemetry,formatCountdown,quotaEntries,quotaPool,freshQuota,quotaRefreshIntervalMs};
  const resolve=runInNewContext(code,env);try{return {...item,result:resolve(item.now)};}catch(e){return {...item,error:/** @type {Error} */ (e).name};}
 });
 const output=JSON.stringify(rows,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/resolve-quota.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quota resolver vectors differ');console.log('quota resolver vectors OK');}else{writeFileSync(dest,output);console.log('wrote quota resolver vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
