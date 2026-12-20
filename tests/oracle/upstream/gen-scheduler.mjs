import {expectPluginVersion, pluginPath} from './plugin-path.mjs';
// Pinned scheduler differential vectors.
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { readFileSync, writeFileSync } from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=pluginPath();
expectPluginVersion(plugin);
const m=await import(pathToFileURL(join(plugin,'scripts/pose-scheduler.mjs')).href);
const tools=['write_file','replace_file_content','delete_file','search','grep_code','view_file','read_x','list_a','open_url_a','browse','webfetch','run_x','exec','terminal','shell','send_command_input','call_mcp_tool','unknown','EDIT'];
const phases=tools.map(tool=>({tool,result:m.toolWorkPhase(tool)}));
const hooks=[];
for(const state of ['sweat','running','coding','thinking','idle',null]) for(const turn of [null,'turn',undefined]) for(const updated of [0,90000,180000]) for(const event of ['Stop','Other']) {
 const hook={state,event,updatedAt:updated,...(turn===undefined?{}:{turnId:turn}),tool:'shell'};
 hooks.push({hook,phase:m.hookWorkPhase(hook),leased:m.leasedWork(hook,180000),recovering:m.isWorkRecovering(hook,180000)});
}
const coercions = [null, 0, true, ['write_file'], ['shell', 3], {}, {toString: 1}, {toString: 1, valueOf: 2}].map(tool => {
 const hook={state:'sweat',tool,errorTool:'read_file'};
 try {return {hook,phase:m.hookWorkPhase(hook),error:false};} catch {return {hook,phase:null,error:true};}
});
// state/resumeState come from the hook state JSON and may be arbitrary JSON values.
const rawStates=[];
for(const state of [null,false,0,1,'coding','wrench','running','sweat','constructor',['coding'],['wrench'],[],[null],['coding','x'],{}, {toString:1}, {toString:1,valueOf:2}]) for(const field of ['state','resumeState']) {
 const hook={[field]:state,state:field==='state'?state:'idle',updatedAt:70000,tool:'shell'};
 try {rawStates.push({hook,phase:m.hookWorkPhase(hook),leased:m.leasedWork(hook,180000),error:false});}
 catch {rawStates.push({hook,phase:null,leased:null,error:true});}
}
// Runtime hook timestamp fields are untrusted JSON; exercise numeric coercion and short-circuiting.
const rawTiming=[];
/** @type {unknown[]} */ const timeValues=[null,false,true,0,70000,179999,180001,'179999','not-a-number',[],[179999],{}, {valueOf:1,toString:2}];
for(const updatedAt of timeValues)for(const event of ['Stop','Other']){
 const hook={state:'coding',event,updatedAt};
 try{rawTiming.push({hook,kind:'lease',value:m.leasedWork(hook,180000),error:false});}catch{rawTiming.push({hook,kind:'lease',value:null,error:true});}
}
for(const turnId of [null,false,0,'',[],{},'turn'])for(const event of [null,'Stop',['Stop'],'Other']){
 const hook={state:'coding',turnId,event,updatedAt:179999};
 rawTiming.push({hook,kind:'lease',value:m.leasedWork(hook,180000),error:false});
}
for(const recoveryUntil of timeValues)for(const errorUntil of timeValues){
 const hook={recoveryUntil,errorUntil};
 try{rawTiming.push({hook,kind:'recovery',value:m.isWorkRecovering(hook,180000),error:false});}catch{rawTiming.push({hook,kind:'recovery',value:null,error:true});}
}
const scripts=[];
for(const events of [
  [['coding',0],['coding',4999],['coding',5000],['reading',5500],['reading',7800],['idle',8000],['idle',10199],['idle',10200]],
  [['thinking',0],['idle',100],['error',200],['wrench',300],['idle',400]],
  [['wrench',0],['wrench',5000],['wrench',10000],['done',11000],['coding',12000]],
]) {
 const schedule=m.createPoseScheduler();
 scripts.push(events.map(([next,now])=>({next,now,result:schedule(next,now)})));
}
// Gemini work variations: media/source repeat avoidance, missing clips and covered restarts.
const geminiIds=['thinking','brainstorm','thinking_chin','notes','head_tilt_wait','coding','holo_desk','coding_laptop','holo_panels','wrench','running_console','running','reading','reading_scroll','searching'];
const shared={brainstorm:'thinking',holo_desk:'coding',wrench:'coding',notes:'reading',holo_panels:'searching'};
const catalogs={
 distinct:geminiIds.map(id=>[id,id+'.webm']),
 shared:geminiIds.map(id=>[id,(shared[id]??id)+'.webm']),
 missing:geminiIds.filter(id=>!['thinking_chin','coding_laptop','running_console','reading_scroll'].includes(id)).map(id=>[id,id+'.webm'])
};
const steps=[['coding',0],['coding',5000],['coding',10000],['coding',15000],['coding',20000],['wrench',21000],['wrench',26000],['wrench',31000],['wrench',36000],['wrench',41000],['done',42000],['thinking',43000],['thinking',48000],['thinking',53000],['thinking',58000],['reading',60000],['reading',64000],['reading',69000],['searching',74000],['searching',79000],['idle',80000],['idle',82200],['idle',84000],['holo_desk',85000],['holo_panels',90000],['coding',95000,true],['coding',96000],['coding',101000]];
const rotations=Object.entries(catalogs).map(([name,media])=>{
 const rotation=m.workRotation('gemini',media.map(([id,video])=>({id,video})));
 const schedule=m.createPoseScheduler();
 return {name,media,rows:steps.map(([next,now,covered=false])=>({next,now,covered,result:schedule(next,now,{rotation,covered})}))};
});
const dest=join(root,'crates/gc-engine/tests/vectors/scheduler.json');const output=JSON.stringify({phases,hooks,coercions,rawStates,rawTiming,scripts,rotations},null,2)+'\n';
if(process.argv.includes('--check')) {if(readFileSync(dest,'utf8')!==output)throw new Error('scheduler vectors differ');console.log('scheduler vectors OK');}else {writeFileSync(dest,output);console.log('wrote scheduler vectors');}
