// Differential summary formatting with an injected normalized model and host limit.
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const dir=mkdtempSync(join(tmpdir(),'gc-summary-oracle-'));let summarize;
try{const file=join(dir,'context.mjs');writeFileSync(file,readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8')+'\nexport { summarize };\n');({summarize}=await import(pathToFileURL(file).href));}finally{rmSync(dir,{recursive:true,force:true});}
/** @type {Array<{steps: unknown[]}>} */
const inputs=JSON.parse(readFileSync(join(root,'crates/gc-engine/tests/vectors/context-ledger.json'),'utf8'));
const models=['','gemini-3.5-flash','claude-sonnet-4-5','gemini-pro-orchestrator','gemini-pro-orchestrator-argon','gpt-oss-120b-medium'];
const rows=inputs.slice(0,30).map(({steps},i)=>{
 const model=models[i%models.length];const options={id:i%2?'conversation':null,known:i%3!==0,updatedAt:12345,model,limit:i%4===0?100000:0,skills:i%5,mcp:i%3};
 const result=summarize(steps,{id:options.id,known:options.known,updatedAt:options.updatedAt,database:{model:options.model,limit:options.limit},counts:{skillsCount:options.skills,mcpCount:options.mcp}});
 return {steps,options,result};
});
const output=JSON.stringify(rows,null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/context-summary.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('context summary vectors differ');console.log('context summary vectors OK');}else{writeFileSync(dest,output);console.log('wrote context summary vectors');}
