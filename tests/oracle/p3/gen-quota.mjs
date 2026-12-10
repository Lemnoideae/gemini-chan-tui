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
const output=JSON.stringify({rows,fresh,signals},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/quota.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('quota vectors differ');console.log('quota vectors OK');}else{writeFileSync(dest,output);console.log('wrote quota vectors');}
