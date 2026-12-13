// Scripted background task monitor vectors.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const {createBackgroundTaskMonitor}=await import(pathToFileURL(join(root,'src/background-tasks.mjs')).href);
const steps=[
 {now:0,running:true,hint:null,probe:false},
 {now:100,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:100,tasksDirHint:'/tmp/tasks'},probe:false},
 {now:1000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:100},probe:true},
 {now:2100,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:100},probe:true},
 {now:30100,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:100},probe:false},
 {now:31000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:100},probe:true},
 {now:32000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:32000},probe:true},
 {now:32100,running:true,hint:{event:'Stop',fullyIdle:false,backgroundTasksActive:true,backgroundStartedAt:32000},probe:true},
 {now:32200,running:true,hint:{event:'Stop',fullyIdle:true,backgroundTasksActive:true,backgroundStartedAt:32000},probe:true},
 {now:33000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:32000},probe:true},
 {now:34000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:34000},probe:true},
 {now:34001,running:false,hint:null,probe:true},
 {now:35000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:35000},probe:true},
 {now:635000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:35000},probe:true},
 {now:636000,running:true,hint:{event:'SessionStart',backgroundTasksActive:true,backgroundStartedAt:636000},probe:true},
 {now:637000,running:true,hint:{backgroundTasksActive:true,backgroundStartedAt:637000},probe:true},
 {now:637001,running:true,hint:{backgroundTasksActive:false},probe:true}
];
/** @typedef {{tasksDirHint:string|null,backgroundStartedAt:number,now:number}} ProbeArgs */
/** @type {ProbeArgs[]} */ let probes=[];let result=false;
const monitor=createBackgroundTaskMonitor({probeActiveTasks:(/** @type {ProbeArgs} */ args)=>{probes.push(args);return result;}});
const rows=steps.map(step=>{probes=[];result=step.probe;return {...step,output:monitor(step.hint,step.running,step.now),probes};});
const output=JSON.stringify({rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/background.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('background vectors differ');console.log('background vectors OK');}else{writeFileSync(dest,output);console.log('wrote background vectors');}
