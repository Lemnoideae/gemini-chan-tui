// Actual startup config and persistence against isolated local companion engines.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,mkdirSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-engine-config-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');delete process.env.HERDR_ENV;delete process.env.KITTY_WINDOW_ID;delete process.env.TERM_PROGRAM;
try {
 const {createCompanionEngine}=await import(pathToFileURL(join(root,'src/state.mjs')).href);
 const cases=[
  {saved:{},opts:{}},
  {saved:{language:'en',extra:'preserve'},opts:{}},
  {saved:{language:'en',configVersion:2,petCount:9,showBubble:false,quietBubbles:false,autoMode:false},opts:{}},
  {saved:{language:'en'},opts:{language:'ja'}},
  {saved:{language:'zh-hant-HK',playerName:'  user  ',scale:' 3 ',skin:'space_test',renderer:'kitty',quotaSelection:'gemini:5h',pinned:'thinking'},opts:{}},
  {saved:{configVersion:2,language:'ko',playerName:' 영희 ',scale:'4x',skin:'saved-skin',renderer:'kitty',petCount:20,transitionMode:'legacy',unknown:{value:5}},opts:{playerName:'철수',language:'zh-HK',scale:'2',skin:'other_skin',renderer:'halfblock',transitionMode:'immediate'}},
  {saved:{language:'en',playerName:' x ',skin:'Bad ID',scale:'7x',renderer:'bad',pinned:'nonexistent',quotaSelection:'bad',petCount:-1,showBubble:'no'},opts:{playerName:null,skin:'-bad',scale:'6X',renderer:'other',transitionMode:'loop-end'}},
  {saved:{configVersion:0,language:'en',scale:2,skin:'default',petCount:9007199254740991},opts:{language:'en',scale:null}},
  {saved:{configVersion:1,language:'fr',playerName:'',petCount:1.5},opts:{language:'',playerName:'   '}},
  {saved:{configVersion:2,language:'ja',playerName:'😀'},opts:{playerName:'😀',scale:'  AUTO  '}},
  {saved:{skin:'a'.repeat(40),quotaSelection:'claude:weekly'},opts:{skin:'b'.repeat(41),transitionMode:'immediate'}},
  {saved:{skin:'a'.repeat(41),quotaSelection:'claude:5h'},opts:{skin:'a_b-9'}}
 ];
 const rows=[];let actionIds=[];
 for(let i=0;i<cases.length;i++){
  const item=cases[i],runtime=join(temp,'run-'+i),file=join(runtime,'tui-config.json');mkdirSync(runtime,{recursive:true});writeFileSync(file,JSON.stringify(item.saved));
  const engine=await createCompanionEngine({...item.opts,paths:{runtimeDir:runtime,tuiConfigPath:file,pluginDir:plugin},enableQuotaPolling:false,presenceDetector:()=>true,backgroundTaskMonitor:()=>false,claimGreeting:()=>false});
  if(!actionIds.length)actionIds=engine.actions.map(/** @param {{id:string}} action */ action=>action.id);
  rows.push({...item,config:engine.config,disk:JSON.parse(readFileSync(file,'utf8'))});engine.dispose();
 }
 const output=JSON.stringify({actionIds,rows},null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/engine-config.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('engine config vectors differ');console.log('engine config vectors OK');}else{writeFileSync(dest,output);console.log('wrote engine config vectors');}
} finally {rmSync(temp,{recursive:true,force:true});}
