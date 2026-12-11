// Node reference outputs for state.mjs pure exports with isolated runtime paths.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,rmSync,readFileSync,writeFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-engine-pure-'));
process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');
try {
 const m=await import(pathToFileURL(join(root,'src/state.mjs')).href);
 const layout=[];for(const pose of ['idle','edge_peek','coding'])for(const meta of [null,{width:512,height:256,cropKind:'wide'},{width:256,height:256,cropKind:'square'},{width:1},{}, {width:0,height:null,cropKind:'other'}])layout.push({pose,meta,result:meta===null?m.getPoseLayout(pose):m.getPoseLayout(pose,meta)});
 const hookValues=[null,{}, {updatedAt:10},{updatedAt:10,conversationId:'a'},{updatedAt:10,conversationId:'b'},{updatedAt:'10'}];
 const telemetryValues=[null,{},...[9,10,11].flatMap(updatedAt=>['idle',' READY ','working'].flatMap(agent_state=>[undefined,'a','b'].map(conversation_id=>({updatedAt,agent_state,conversation_id}))))];
 const telemetry=[];for(const hook of hookValues)for(const tel of telemetryValues)telemetry.push({hook,tel,result:m.isTelemetryCancellingHookWork(hook,tel)});
 const environments=[{}, {HERDR_ENV:'1'}, {KITTY_WINDOW_ID:'0'}, {KITTY_WINDOW_ID:''},...['Ghostty','WEZTERM','herdr','kitty','xterm'].map(TERM_PROGRAM=>({TERM_PROGRAM}))].map(env=>({env,result:m.detectDefaultRenderer(env)}));
 const actions=[{id:'a',idleAmbient:true,group:'work'},{id:'b',idleAmbient:true,group:'vibe'},{id:'c',idleAmbient:1},{id:'d',idleAmbient:true}];
 const reward=m.createTokenReward();const rewards=[];
 for(const input of [
  {turnId:'a',conversationId:'c',context:{conversationId:'c',usedTokens:10000}},
  {completedTurnId:'a',conversationId:'c',context:{conversationId:'other',usedTokens:26000}},
  {completedTurnId:'a',conversationId:'c',context:{conversationId:'c',usedTokens:24999}},
  {completedTurnId:'a',conversationId:'c',context:{conversationId:'c',usedTokens:25000}},
  {completedTurnId:'a',conversationId:'c',context:{conversationId:'c',usedTokens:30000}},
  {turnId:'b',conversationId:'c',context:{conversationId:'c',usedTokens:30000}},
  {completedTurnId:'b',conversationId:'c',state:'error',context:{conversationId:'c',usedTokens:50000}},
  {completedTurnId:'b',conversationId:'c',state:'done',context:{conversationId:'c',usedTokens:50000}},
  {turnId:'c',conversationId:'x',context:{conversationId:'x',usedTokens:100}},
  {completedTurnId:'c',conversationId:'y',context:{conversationId:'y',usedTokens:20000}},
 ])rewards.push({input,result:reward(input)});
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name */
 function privateBody(name){const start=source.indexOf(`function ${name}(`),end=source.indexOf('\n  }',start);if(start<0||end<0)throw new Error(`missing ${name}`);return source.slice(start,end+4);}
 const durationFn=privateBody('resolveBubbleDuration'),expiredFn=privateBody('isBubbleExpired');
 const durations=[null,-10,0,0.5,6200,12345,'20',false,{}].map(value=>({value,result:runInNewContext(`${durationFn}\nresolveBubbleDuration(value)`,{value,DEFAULT_BUBBLE_DURATION_MS:6200})}));
 const expired=[];for(const bubble of [null,{}, {expiresAt:null},{expiresAt:'10'},{expiresAt:0},{expiresAt:99},{expiresAt:100},{expiresAt:101}])expired.push({bubble,now:100,result:runInNewContext(`${expiredFn}\nisBubbleExpired(bubble, now)`,{bubble,now:100})});
 const output=JSON.stringify({layout,telemetry,environments,actions,filtered:m.filterIdleAmbientActions(actions),rewards,durations,expired},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/engine-pure.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('engine pure vectors differ');console.log('engine pure vectors OK');}else{writeFileSync(dest,output);console.log('wrote engine pure vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
