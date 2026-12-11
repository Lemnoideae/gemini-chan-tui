// Extract the exact private helper bodies from the frozen local source, without changing it.
import {readFileSync,writeFileSync} from 'node:fs';
import {dirname,join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const source=readFileSync(join(root,'src/state.mjs'),'utf8');
/** @param {string} name */
function body(name){const start=source.indexOf(`function ${name}(`);if(start<0)throw new Error(`missing ${name}`);const end=source.indexOf('\n}',start);if(end<0)throw new Error(`unterminated ${name}`);return source.slice(start,end+2);}
const parse=runInNewContext(`${body('compactTokens')}\n${body('parseTelemetryContext')}\nparseTelemetryContext`);
const contexts=[null,{},[],{context_window:null},{context_window:[]},{context_window:{}},
 {conversation_id:'c',session_id:'s',context_window:{context_window_size:1000,current_usage:{input_tokens:100,cache_read_input_tokens:200,cache_creation_input_tokens:10,output_tokens:30}}},
 {conversation_id:'',session_id:'s',context_window:{context_window_size:200000,total_input_tokens:12345,total_output_tokens:11,used_percentage:99.5}},
 {context_window:{context_window_size:1000,used_percentage:12.55}},
 {context_window:{context_window_size:1000,used_percentage:-15}},
 {context_window:{context_window_size:1000,used_percentage:130}},
 {context_window:{current_usage:{input_tokens:-10,cache_read_input_tokens:5}}},
 {context_window:{context_window_size:0,current_usage:{input_tokens:1500000,cache_read_input_tokens:0,cache_creation_input_tokens:0,output_tokens:0}}},
 ...[0,1,999.5,1000,99500,99950,100000,999999,1000000,9999999].map(n=>({context_window:{context_window_size:20000000,total_input_tokens:n}})),
 {context_window:{context_window_size:100,current_usage:{input_tokens:0,cache_read_input_tokens:0},total_input_tokens:75}},
 {context_window:{context_window_size:100,current_usage:{input_tokens:null,cache_read_input_tokens:20},total_input_tokens:70,used_percentage:75}}];
const output=JSON.stringify(contexts.map(input=>({input,result:parse(input)})),null,2)+'\n';
const dest=join(root,'crates/gc-engine/tests/vectors/telemetry-context.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('telemetry context vectors differ');console.log('telemetry context vectors OK');}else{writeFileSync(dest,output);console.log('wrote telemetry context vectors');}
