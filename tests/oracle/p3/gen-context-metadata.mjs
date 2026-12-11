// Pinned upstream protobuf model metadata vectors.
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const dir=mkdtempSync(join(tmpdir(),'gc-metadata-oracle-'));let metadataModel,protoFields,nested;
try{const file=join(dir,'context.mjs');writeFileSync(file,readFileSync(join(plugin,'scripts/context-engine.mjs'),'utf8')+'\nexport { metadataModel, protoFields, nested };\n');({metadataModel,protoFields,nested}=await import(pathToFileURL(file).href));}finally{rmSync(dir,{recursive:true,force:true});}
/** @param {number} n */
function vi(n){const out=[];while(n>=128){out.push((n%128)|128);n=Math.floor(n/128);}out.push(n);return out;}
/** @param {number} field @param {number} n */
const number=(field,n)=>[...vi(field*8),...vi(n)];
/** @param {number} field @param {number[]} bytes */
const bytes=(field,bytes)=>[...vi(field*8+2),...vi(bytes.length),...bytes];
/** @param {string} text */
const utf8=text=>[...new TextEncoder().encode(text)];
const cases=[
 {step:true,bytes:bytes(24,bytes(12,utf8('Claude 4.5 Sonnet')))},
 {step:true,bytes:bytes(24,number(1,1035))},
 {step:true,bytes:[...bytes(24,number(1,9999)),...bytes(9,number(1,1036))]},
 {step:true,bytes:bytes(24,[...bytes(12,utf8('gemini-3-flash-agent-a')),...number(1,1018)])},
 {step:true,bytes:bytes(24,bytes(12,utf8('gemini-3-flash-agent-b')))},
 {step:false,bytes:bytes(1,bytes(19,utf8('Gemini 3.5 Flash (High)')))},
 {step:false,bytes:bytes(1,[...number(3,9999),...bytes(4,number(1,1404))])},
 {step:false,bytes:bytes(1,[...bytes(19,utf8('unknown')),...bytes(21,utf8('claude-opus-4-6'))])},
 {step:true,bytes:[...bytes(24,number(1,1016)),0xff]},
 {step:true,bytes:[194,1,5,1]}, {step:false,bytes:[]}
];
const limits=[bytes(10,bytes(2,number(5,256000))),bytes(10,bytes(2,number(5,0))),bytes(10,bytes(2,number(5,9007199254740992))),[82,3,18,5,1],[]];
const data={models:cases.map(c=>({...c,result:metadataModel(Uint8Array.from(c.bytes),c.step)??null})),limits:limits.map(bytes=>{const value=nested(nested(protoFields(Uint8Array.from(bytes)),10),2).get(5);return {bytes,result:Number.isSafeInteger(value)&&value>0?value:null};})};
const output=JSON.stringify(data,null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/context-metadata.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('metadata vectors differ');console.log('context metadata vectors OK');}else{writeFileSync(dest,output);console.log('wrote context metadata vectors');}
