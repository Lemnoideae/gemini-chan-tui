// Reference the exact private state.mjs quota parsers without modifying the frozen file.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-engine-quota-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');process.env.TZ='UTC';
try {
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name */
 function body(name){const start=source.indexOf(`function ${name}(`);if(start<0)throw new Error(`missing ${name}`);const end=source.indexOf('\n}',start);if(end<0)throw new Error(`unterminated ${name}`);return source.slice(start,end+2);}
 const start=source.indexOf('const TELEMETRY_BUCKET_TO_ID =');const end=source.indexOf(']);',start);if(start<0||end<0)throw new Error('missing mapping');
 const m=runInNewContext(`${source.slice(start,end+3)}\n${body('selectQuotaPool')}\n${body('parsePluginQuota')}\n${body('parseTelemetryQuota')}\n({parsePluginQuota,parseTelemetryQuota})`);
 const {formatCountdown}=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
 const {quotaEntries,quotaPool}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota.mjs')).href);
 const now=1700000000000;
 const telemetry=[null,{},[],{x:{}},{'gemini-weekly':{remaining_fraction:0.249,reset_in_seconds:3600},'3p-5h':{remaining_fraction:0.9,reset_in_seconds:-5}},
  {'3p-weekly':{remaining_fraction:1.5,reset_time:'2023-11-14T23:13:20Z'},'gemini-5h':{remaining_fraction:-0.1,reset_time:'2023-11-14T22:13:20Z'}},
  {a:{remaining_fraction:0.5},b:{remaining_fraction:0.5},c:{remaining_fraction:0.49,disabled:true}},
  {x:{remaining_fraction:0.25,reset_time:'',reset_in_seconds:60}},
  {x:{remaining_fraction:0.1,reset_time:'invalid'}},
  {x:{remaining_fraction:'0.2'},y:null},
  {x:{remaining_fraction:0.1,reset_in_seconds:1e20}}];
 const quotas=[null,{}, {available:false,windows:{geminiWeekly:{fraction:0.2}}},
  {available:true,windows:{geminiWeekly:{fraction:0.1,resetTime:'2023-11-14T23:13:20Z'},gemini5h:{fraction:0.5,resetTime:null},claudeWeekly:{fraction:0.1,resetTime:'2023-11-14T22:14:20Z'}}},
  {available:true,windows:{geminiWeekly:{fraction:-0.1},gemini5h:{fraction:1.1},claude5h:{fraction:0.25,resetTime:''}}}];
 const rows=[];
 for(const input of telemetry)for(const language of ['en','ko'])for(const selection of [null,'gemini:weekly','a']){
  try {rows.push({kind:'telemetry',input,now,language,selection,updatedAt:1234,result:m.parseTelemetryQuota(input,now,language,formatCountdown,selection,1234)});}catch(e){rows.push({kind:'telemetry',input,now,language,selection,updatedAt:1234,error:/** @type {Error} */ (e).name});}}
 for(const input of quotas)for(const language of ['en','ko'])for(const selection of [null,'claude:weekly']){
  rows.push({kind:'plugin',input,now,language,selection,updatedAt:1234,stale:true,source:'snapshot',result:m.parsePluginQuota(input,'snapshot',1234,true,now,language,formatCountdown,quotaEntries,quotaPool,selection)});}
 process.env.TZ='America/New_York';
 for(const reset of ['2023-11-14T19:13:20','2024-03-10T02:30:00'])for(const language of ['en','ko']){
  const input={x:{remaining_fraction:0.2,reset_time:reset}};
  rows.push({kind:'telemetry',input,now,language,selection:null,updatedAt:1234,tz:'America/New_York',result:m.parseTelemetryQuota(input,now,language,formatCountdown,null,1234)});
 }
 const output=JSON.stringify(rows,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/engine-quota.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('engine quota vectors differ');console.log('engine quota vectors OK');}else{writeFileSync(dest,output);console.log('wrote engine quota vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
