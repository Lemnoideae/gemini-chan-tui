// Probe upstream context host customization counts and model selection.
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const dir=mkdtempSync(join(tmpdir(),'gc-context-host-'));let customizationCounts,summarize;
try{const file=join(dir,'context.mjs');writeFileSync(file,readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8')+'\nexport { customizationCounts, summarize };\n');({customizationCounts,summarize}=await import(pathToFileURL(file).href));}finally{rmSync(dir,{recursive:true,force:true});}
const {home,appData,models}=JSON.parse(process.argv[2]);
const counts=customizationCounts(appData,home);
const results=models.map((/** @type {{database:string,selected:string,steps:unknown[]}} */ item)=>summarize(item.steps,{database:{model:item.database},selected:item.selected}).model);
process.stdout.write(JSON.stringify({counts,models:results}));
