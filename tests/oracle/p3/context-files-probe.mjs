// Probe upstream transcript file selection and merge against shared fixtures.
import {mkdtempSync,readFileSync,rmSync,utimesSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const tmp=mkdtempSync(join(tmpdir(),'gc-context-files-'));let transcriptFiles,parseSteps,mergeSteps,selectedModel;
try{const file=join(tmp,'context.mjs');writeFileSync(file,readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8')+'\nexport { transcriptFiles, parseSteps, mergeSteps, selectedModel };\n');({transcriptFiles,parseSteps,mergeSteps,selectedModel}=await import(pathToFileURL(file).href));}finally{rmSync(tmp,{recursive:true,force:true});}
const {brain,id,appData,fullTime,compactTime}=JSON.parse(process.argv[2]);
const logs=join(brain,id,'.system_generated','logs');
if(fullTime!==null)utimesSync(join(logs,'transcript_full.jsonl'),fullTime,fullTime);
if(compactTime!==null)utimesSync(join(logs,'transcript.jsonl'),compactTime,compactTime);
const [full,compact]=transcriptFiles(brain,id);
const read=(/** @type {{path:string}|null} */ file)=>file?parseSteps(readFileSync(file.path,'utf8')):[];
const steps=mergeSteps(read(full),read(compact),compact?.info.mtimeMs<full?.info.mtimeMs);
const updatedAt=Math.max(full?.info.mtimeMs??0,compact?.info.mtimeMs??0);
let model=null;try{model=selectedModel(readFileSync(join(appData,'antigravity_state.pbtxt'),'utf8'));}catch{}
process.stdout.write(JSON.stringify({steps,updatedAt,model}));
