// Expose private helpers from a temporary copy; pinned upstream stays unchanged.
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const dir=mkdtempSync(join(tmpdir(),'gc-context-oracle-'));
let parseSteps,mergeSteps,estimateText,estimateStep;
try {
 const src=readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8');
 const file=join(dir,'context.mjs');writeFileSync(file,src+'\nexport { parseSteps, mergeSteps, estimateText, estimateStep };\n');
 ({parseSteps,mergeSteps,estimateText,estimateStep}=await import(pathToFileURL(file).href));
} finally {rmSync(dir,{recursive:true,force:true});}
const texts=['', '{"type":"USER_INPUT","content":"hi"}\n{"type":"PLANNER_RESPONSE","step_index":1}\n{"type":', 'null\n1\n{"type":4}\n{"type":"SYSTEM"}\n{"type":""}\r\n', '{"type":"USER_INPUT","text":"\\ud800"}'];
/** @param {number} step_index @param {string} content */
const row=(step_index,content)=>({type:'USER_INPUT',step_index,content});
const a=row(1,'a'),b=row(2,'b'),c=row(3,'c'),b2={...b,content:'updated',extra:true};
const x={type:'GENERIC',created_at:'2026-01-01T00:00:00Z'},y={type:'GENERIC',created_at:'2026-01-01T00:00:01Z'};
const merges=[
 [[],[a],false],[[a],[],false],[[a,b],[a,b2,c],false],[[a,b],[a,b2,c],true],
 [[a,b],[b2,row(1,'old'),c],false],[[a,b],[row(9,'fresh')],true],
 [[x],[y],false],[[x],[y],true],[[{type:'GENERIC'}],[{type:'USER_INPUT'}],false],
 [[{type:'GENERIC'}],[{type:'USER_INPUT'}],true],[[a,b,b],[b2,c],false]
];
const samples=[null,123,'','hello','한글과 영어 mixed','😀'.repeat(50),'{'.repeat(8)+'a'.repeat(92),'{'.repeat(9)+'a'.repeat(91),'a'.repeat(2000)+'{'.repeat(100),'{'.repeat(2000)+'a'.repeat(100),...Array.from({length:250},(_,i)=>'a'.repeat(i))];
const steps=[{}, {content:'hello'}, {content:'{"x":1}',media:[1,2]}, {content:42,media:'not-array'}];
const data={parses:texts.map(text=>({text,steps:parseSteps(text)})),merges:merges.map(([full,compact,older])=>({full,compact,older,result:mergeSteps(full,compact,older)})),estimates:samples.map(value=>({value,result:estimateText(value)})),stepEstimates:steps.map(step=>({step,result:estimateStep(step)}))};
const output=JSON.stringify(data,null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/context-transcript.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('context transcript vectors differ');console.log('context transcript vectors OK');}else{writeFileSync(dest,output);console.log('wrote context transcript vectors');}
