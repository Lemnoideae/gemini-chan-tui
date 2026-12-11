// Exercise the real private file-refresh and hint-selection functions with isolated runtime files.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync,renameSync,statSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-engine-files-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');
try {
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name @param {string} ending */
 function body(name,ending='\n  }') {const start=source.indexOf(`function ${name}(`);const end=source.indexOf(ending,start);if(start<0||end<0)throw new Error(`missing ${name}`);return source.slice(start,end+ending.length);}
 const hintStart=source.indexOf('    const fingerprint = statFingerprint(paths.hookHintPath);');const hintEnd=source.indexOf('    const running = detectPresence(',hintStart);if(hintStart<0||hintEnd<0)throw new Error('missing tick hint');
 const {readJson}=await import(pathToFileURL(join(root,'src/paths.mjs')).href);
 const {readHookState}=await import(pathToFileURL(join(plugin,'scripts/runtime-paths.mjs')).href);
 const paths={runtimeDir:temp,hookStatePath:join(temp,'hook'),activeConversationPath:join(temp,'active-conversation.json'),telemetryPath:join(temp,'telemetry'),quotaSnapshotPath:join(temp,'snapshot'),hookHintPath:join(temp,'hint')};
 const sourceCode=`${body('statFingerprint','\n}')}\n(() => {let hookState=null, telemetry=null, quotaSnapshot=null, hookFp=null, quotaSnapshotFp=null, telemetryFp=null, hintFile=null, hintFp=null, activeHint=null, lastActivity=500, lastHookEventId=null, lastStopHookEventId=null, requests=0;const quotaPoller={refresh(){requests++}};${body('maybeRefreshQuotaOnStop')}\n${body('refreshFiles')}\nreturn {observe(now,tick){const before=requests;refreshFiles(now);if(tick){${source.slice(hintStart,hintEnd)}}return {hook:hookState,telemetry,snapshot:quotaSnapshot,hint:activeHint,activity:lastActivity,refresh:requests-before}}};})()`;
 const state=runInNewContext(sourceCode,{statSync,readJson,readHookState,paths,join,EXPLICIT_IDLE_TELEMETRY_STATES:new Set(['idle','waiting','ready'])});
 const sessions={latestConversationId:'a',sessions:{a:{conversationId:'a',updatedAt:100000,event:'PreToolUse',eventId:'a1'},b:{conversationId:'b',updatedAt:100001,event:'PreToolUse',eventId:'b1'}}};
 const steps=[
  {op:'refresh',now:100000},
  {op:'write',file:'active',data:{conversationId:'a',activatedAt:100000,updatedAt:100000}},
  {op:'write',file:'hook',data:sessions},
  {op:'refresh',now:100000},
  {op:'write',file:'telemetry',data:{conversation_id:'b',agent_state:'idle',updatedAt:100002}},
  {op:'refresh',now:100002},
  {op:'write',file:'telemetry',data:{conversation_id:'b',agent_state:'working',updatedAt:100003}},
  {op:'refresh',now:100003},
  {op:'write',file:'hook',data:{...sessions,sessions:{...sessions.sessions,b:{conversationId:'b',updatedAt:100004,event:'Stop',eventId:'stop-b'}}}},
  {op:'write',file:'snapshot',data:{quota:{available:true},quotaUpdatedAt:100004}},
  {op:'write',file:'hint',data:{activeConversationId:'a',conversations:{a:{phase:'reading',updatedAt:100004},b:{phase:'coding',updatedAt:100004}}}},
  {op:'tick',now:100004},
  {op:'tick',now:100005},
  {op:'write',file:'telemetry',data:{conversation_id:'a',agent_state:'working',updatedAt:100006}},
  {op:'refresh',now:100006},
  {op:'tick',now:100006},
  {op:'write',file:'hint',data:{activeConversationId:'b',conversations:{a:{phase:'reading',updatedAt:102007},b:{phase:'coding',updatedAt:100006}}}},
  {op:'tick',now:100006},
  {op:'tick',now:100007},
  {op:'remove',file:'hook'},
  {op:'refresh',now:100008},
  {op:'tick',now:100008},
  {op:'write',file:'telemetry',data:{conversation_id:'b',agent_state:'idle',updatedAt:100009}},
  {op:'refresh',now:100009},
  {op:'remove',file:'snapshot'},
  {op:'remove',file:'hint'},
  {op:'tick',now:100010},
  {op:'write',file:'hook',data:{latestConversationId:'a',sessions:{a:{conversationId:'a',updatedAt:100011,event:'Stop',eventId:'stop-a-2'},b:{conversationId:'b',updatedAt:100011,event:'Stop',eventId:'stop-b-2'}}}},
  {op:'write',file:'telemetry',data:{conversation_id:'a',agent_state:'working',updatedAt:100011}},
  {op:'refresh',now:100011},
  {op:'write',file:'telemetry',data:null},
  {op:'write',file:'snapshot',data:null},
  {op:'tick',now:100012}
 ];
 /** @type {Record<string,string>} */const names={hook:paths.hookStatePath,active:paths.activeConversationPath,telemetry:paths.telemetryPath,snapshot:paths.quotaSnapshotPath,hint:paths.hookHintPath};
 for(const step of steps){if(step.op==='write'){const name=names[/** @type {string} */ (step.file)];writeFileSync(name+'.tmp',JSON.stringify(step.data));renameSync(name+'.tmp',name);}else if(step.op==='remove')rmSync(names[/** @type {string} */ (step.file)],{force:true});else Object.assign(step,{result:state.observe(step.now,step.op==='tick')});}
 const output=JSON.stringify(steps,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/engine-files.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('engine files vectors differ');console.log('engine files vectors OK');}else{writeFileSync(dest,output);console.log('wrote engine files vectors');}
}finally{rmSync(temp,{recursive:true,force:true});}
