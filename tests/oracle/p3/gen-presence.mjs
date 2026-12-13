// Scripted process detector and fallback vectors.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const {createAntigravityDetector}=await import(pathToFileURL(join(root,'src/antigravity-presence.mjs')).href);
const steps=[
 {now:0,scan:[],hook:{updatedAt:0}},
 {now:1000,scan:[{pid:1000001,comm:'agy',argv:['agy']}]},
 {now:2000,scan:[{pid:1000001,comm:'agy',argv:['agy']}]},
 {now:4000,scan:[{pid:42,comm:'agy',argv:['agy']}]},
 {now:6000,scan:[{pid:1000001,comm:'agy',argv:['agy','/tmp/GEMINI-CHAN-TUI']}]},
 {now:8000,scan:[{pid:1000001,comm:'other',argv:['/opt/Antigravity-IDE']}]},
 {now:10000,scan:[{pid:1000001,comm:'other',argv:['/opt/language_server_linux_amd64']}]},
 {now:12000,scan:[{pid:1000001,comm:'other',argv:['/opt/antigravity-cli-helper']}]},
 {now:14000,scan:null,hook:{updatedAt:14000}},
 {now:16000,scan:null,hook:{updatedAt:1000}},
 {now:18000,scan:null,hook:{updatedAt:18001},telemetry:{updatedAt:17999}},
 {now:20000,scan:null,hook:{updatedAt:'20000'},telemetry:{updatedAt:5000}},
 {now:22000,scan:[],hook:{updatedAt:22000}},
 {now:24000,scan:[{pid:1000001,comm:'AGY',argv:[]}]},
 {now:26000,scan:[{pid:1000001,comm:'agy',argv:['/opt/other','gemini-chan-overlay']}]},
];
/** @type {Array<{pid:number,comm:string,argv:string[]}> | null} */ let entries=[];let calls=0;
const detector=createAntigravityDetector({selfPids:[42],scanProc:()=>{calls++;return entries;}});
const rows=steps.map(step=>{entries=step.scan;return {...step,output:detector(step.now,step.hook??null,step.telemetry??null),calls};});
const output=JSON.stringify({rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/presence.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('presence vectors differ');console.log('presence vectors OK');}else{writeFileSync(dest,output);console.log('wrote presence vectors');}
