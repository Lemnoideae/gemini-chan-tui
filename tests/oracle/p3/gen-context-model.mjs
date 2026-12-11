// Pinned upstream model normalization and enumeration vectors.
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const dir=mkdtempSync(join(tmpdir(),'gc-model-oracle-'));let modelSlug,selectedModel,modelIds;
try{const file=join(dir,'context.mjs');writeFileSync(file,readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8')+'\nexport { modelSlug, selectedModel, modelIds };\n');({modelSlug,selectedModel,modelIds}=await import(pathToFileURL(file).href));}finally{rmSync(dir,{recursive:true,force:true});}
const models=['',' Gemini 3.5 Flash (High) ','Claude 4.5 Sonnet','claude-4.6-opus-thinking','Claude Sonnet 4.5','gemini-pro-orchestrator','GPT-OSS-120B-Medium','foo(a(b)','foo (A) (B)','a\t\u00a0b','İ Σ','claude-3-5-haiku-more','claude-3-sonnetfoo'];
const selected=['','last_selected_agent_model: "MODEL_PLACEHOLDER_M16"','last_selected_agent_model: MODEL_PLACEHOLDER_M999','last_selected_agent_model: MODEL_GOOGLE_GEMINI_2_5_PRO','last_selected_agent_model: MODEL_GOOGLEGEMINI_2_5_PRO','last_selected_agent_model: MODEL_OPENAIGPT_OSS_120B_MEDIUM','last_selected_agent_model: MODEL_GEMINI_2_5_FLASH','last_selected_agent_model: MODEL_OPENAI_GPT_OSS_120B_MEDIUM','last_selected_agent_model: MODEL_CLAUDE_4_5_HAIKU','last_selected_agent_model: "Claude-4.5-Sonnet"','last_selected_agent_model: unknown','last_selected_agent_model nope\nlast_selected_agent_model: gemini-3-flash'];
const data={models:models.map(input=>({input,output:modelSlug(input)})),selected:selected.map(input=>({input,output:selectedModel(input)})),ids:Object.entries(modelIds).map(([id,output])=>({id:Number(id),output}))};
const output=JSON.stringify(data,null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/context-model.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('context model vectors differ');console.log('context model vectors OK');}else{writeFileSync(dest,output);console.log('wrote context model vectors');}
