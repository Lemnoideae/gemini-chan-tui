// Node filesystem vectors and a subprocess mode for mixed-process claim tests.
import {dirname,join} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {existsSync,mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {claimRoutineGreeting,withFileLock}=await import(pathToFileURL(join(plugin,'scripts/runtime-paths.mjs')).href);
if(process.argv[2]==='--hold') {
 withFileLock(process.argv[3],()=>{writeFileSync(process.argv[4],'ready');const deadline=Date.now()+10_000;const wait=new Int32Array(new SharedArrayBuffer(4));while(!existsSync(process.argv[5]) && Date.now()<deadline)Atomics.wait(wait,0,0,10);});
} else if(process.argv[2]==='--claim') {
 console.log(claimRoutineGreeting(process.argv[4],process.argv[5],process.argv[6],process.argv[3])?'true':'false');
} else {
 const dir=mkdtempSync(join(tmpdir(),'gc-p3-greeting-'));const path=join(dir,'greetings.json');
 try {
  const steps=[
   {surface:'desktop',day:'2026-01-01',scene:'morning'}, {surface:'desktop',day:'2026-01-01',scene:'morning'},
   {surface:'sidecar',day:'2026-01-01',scene:'morning'}, {surface:'desktop',day:'2026-01-01',scene:'late_night'},
   {surface:'wrong',day:'2026-01-01',scene:'morning'}, {surface:'desktop',day:'26-01-01',scene:'morning'},
   ...Array.from({length:8},(_,i)=>({surface:'desktop',day:`2026-02-${String(i+1).padStart(2,'0')}`,scene:'morning'})),
   {surface:'desktop',day:'2026-01-01',scene:'morning'}
  ];
  const rows=steps.map(step=>{const output=claimRoutineGreeting(step.surface,step.day,step.scene,path);let stored=null;try{stored=JSON.parse(readFileSync(path,'utf8'));}catch{}return {...step,output,stored};});
  const output=JSON.stringify({rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/greeting.json');
  if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('greeting vectors differ');console.log('greeting vectors OK');}else{writeFileSync(dest,output);console.log('wrote greeting vectors');}
 } finally {rmSync(dir,{recursive:true,force:true});}
}
