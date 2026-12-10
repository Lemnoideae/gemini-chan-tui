// Differential vectors for the pinned routine implementation.
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { readFileSync, writeFileSync } from 'node:fs';
import { mulberry32 } from '../prng.mjs';
const root = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const plugin = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini', 'config', 'plugins', 'gemini-chan');
if (JSON.parse(readFileSync(join(plugin, 'package.json'),'utf8')).version !== '1.2.0') throw new Error('expected plugin 1.2.0');
const { evaluateRoutine, pickRoutineAmbient, resolveSleepEdgeClip } = await import(pathToFileURL(join(plugin,'scripts/routine.mjs')).href);
process.env.TZ = 'UTC';
const times = [Date.UTC(2024,0,1,0),Date.UTC(2024,1,29,3,59),Date.UTC(2024,1,29,4),...Array.from({length:24*4},(_,i)=>Date.UTC(2024,5,1,0,i*15)),Date.UTC(2025,0,1,0)];
const routines = times.map(ms=>({ms,value:evaluateRoutine(new Date(ms))}));
const ids = ['idle','coffee','morning_stretch','noon_wrist_stretch','edge_peek','quota_half','pet_nuzzle','spin','wave','bedtime_blanket','evening_lamp','music','reading'];
const picks = [];
for (const hour of [0,8,12,18]) for (const seed of [0,1,42,0xdeadbeef]) for (const nearEdge of [false,true]) for (const quotaTier of ['half','normal']) for (const lastActionId of [null,'coffee']) {
  const routine = evaluateRoutine(new Date(Date.UTC(2024,5,1,hour)));
  const word = mulberry32(seed); let calls=0;
  const value=pickRoutineAmbient(ids.map(id=>({id})),{routine,nearEdge,quotaTier,lastActionId},()=>{calls++;return word()/4294967296});
  picks.push({hour,seed,nearEdge,quotaTier,lastActionId,result:value?.id??null,calls});
}
const edges=[];
for (const hour of [0,8,12]) for (const prev of ['idle','sleeping']) for (const next of ['idle','sleeping']) for (const work of [false,true]) for (const ids of [[],['bedtime_blanket','morning_stretch','wake_peek'],['wake_peek']]) {
  const routine=evaluateRoutine(new Date(Date.UTC(2024,5,1,hour)));
  edges.push({hour,prev,next,work,ids,result:resolveSleepEdgeClip(prev,next,{routine,hasActiveWork:work,availableActionIds:new Set(ids)})});
}
const output=JSON.stringify({routines,ids,picks,edges},null,2)+'\n';
const dest=join(root,'crates/gc-engine/tests/vectors/routine.json');
if (process.argv.includes('--check')) { if (readFileSync(dest,'utf8')!==output) throw new Error('routine vectors differ'); console.log('routine vectors OK'); }
else { writeFileSync(dest,output); console.log('wrote routine vectors'); }
