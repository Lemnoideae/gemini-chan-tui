import {expectPluginVersion, pluginPath} from './plugin-path.mjs';
// Node vectors for the character registry, model-linked selection, parallel work pairs,
// exhausted quota families and the role duet tracker.
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=pluginPath();
expectPluginVersion(plugin);
const load=name=>import(pathToFileURL(join(plugin,name)).href);
const registry=await load('scripts/character-registry.mjs'),selection=await load('scripts/character-selection.mjs'),
  duet=await load('scripts/role-duet.mjs'),runtime=await load('scripts/runtime-paths.mjs'),
  quota=await load('sidecars/gemini_chan/quota.mjs');
/** @type {{id:string}[]} */
const catalog=JSON.parse(readFileSync(join(plugin,'sidecars/gemini_chan/actions.json'),'utf8'));

const claude=registry.getCharacter('claude');
const compiled=registry.compileActions(catalog,claude).map(({id,mediaId,frames,video})=>({id,mediaId,frames,video}));
const registryOut={coreActions:registry.claudeCoreActions,fallback:claude.actionFallback,compiled,
  workVariants:registry.workVariants,names:{gemini:registry.getCharacter('gemini').name,claude:claude.name}};

const models=[undefined,null,7,'','x','gemini','gemini-','gemini-4-neon','Gemini 4 Neon','models/gemini-3',' MODELS/Claude  Sonnet 5 ',
  'claude-sonnet-5-5','Claude Opus 4.6 (Thinking)','claude','gpt-oss-120b','x-claude-4','4-gemini','claude\tfable','a.b_c-1','é-gemini','a'.repeat(128),'a'.repeat(129)];
const normalized=models.map(value=>({value:value??null,result:selection.normalizeCharacterModel(value)??null}));
const conversations=[];
const ids=[undefined,'','a','b'];
const slugs=[undefined,'gemini-4-neon','claude-sonnet-5-5','gpt-5','!!'];
for(const characterMode of ['auto','gemini','claude'])for(const defaultCharacter of ['gemini','claude'])
  for(const conversationId of ids)for(const hookId of characterMode==='auto'?['a','b']:['a'])for(const hookModel of slugs)for(const contextModel of slugs){
    const config={characterMode,defaultCharacter};
    const context={conversationId:'a',model:contextModel},hook={conversationId:hookId,modelSlug:hookModel};
    conversations.push({config,context,hook,conversationId:conversationId??null,
      result:selection.characterForConversation(config,context,hook,conversationId)});
  }

// A small deterministic generator for tracker and session inputs.
let seed=20261220;
const random=n=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return Math.floor(seed/4294967296*n);};
const pick=list=>list[random(list.length)];

const trackers=[];
const pairKey=(a,b,c,d)=>JSON.stringify([a,b,c,d]);
const keys=[pairKey('a','t1','b','t2'),pairKey('a','t3','c','t4'),pairKey('d','t5','e','t6')];
for(let run=0;run<120;run++){
  const observe=duet.createRoleDuetTracker(),steps=[];
  let now=0;
  for(let i=0;i<24;i++){
    now+=pick([1,500,1500,5000,15000,16000]);
    const pairs=pick([[],[],[[keys[0],true]],[[keys[1],false]],[[keys[0],true],[keys[1],true]],[[keys[2],true]]]);
    const state={characterId:pick(['gemini','claude']),characterMode:pick(['auto','auto','auto','auto','gemini','claude']),
      characterEvidence:pick(['hook','hook','conversation','other-model','fallback','fixed',undefined]),
      conversationId:pick(['a','a','a','a','b','d',undefined]),duetChildConversation:random(10)===0,
      ...(pairs.length&&{parallelDuet:JSON.stringify(pairs)}),duetInferredConversation:random(3)===0,duetInferredWork:random(2)===0,
      exhaustedDuetFamilies:pick(['','gemini','gemini','claude','claude','gemini,claude',undefined]),
      combinedDuets:random(5)?{parallel:'parallel.webm'}:{}};
    const eligible=random(5)!==0;
    steps.push({state,eligible,now,result:observe(state,eligible,now)??null});
  }
  trackers.push(steps);
}
const films=[];
for(const scene of ['highfive','parallel','relief'])for(const departing of [undefined,'gemini','claude'])
  for(let mask=0;mask<16;mask++){
    const available=Object.fromEntries(['highfive','parallel','relief','relief_claude'].filter((_,i)=>mask&(1<<i)).map(n=>[n,n]));
    const result=duet.resolveDuetFilm({scene,departing},available);
    films.push({scene,departing:departing??null,available:Object.keys(available),result:{scene:result.scene,film:result.url??null}});
  }

const now=Date.parse('2026-12-20T00:00:00Z');
const resets=[null,'2026-12-19T23:59:59Z','2026-12-20T00:00:00Z','2026-12-20T00:00:01Z','garbage'];
const exhausted=[];
for(let run=0;run<200;run++){
  const windows={};
  for(const key of ['gemini5h','geminiWeekly','claude5h','claudeWeekly'])
    if(random(4))windows[key]={fraction:pick([0,0,0.5,1]),resetTime:pick(resets)};
  exhausted.push({windows,now,result:quota.exhaustedQuotaFamilies({available:true,windows},now)});
}

const pairs=[];
const dir=mkdtempSync(join(tmpdir(),'gc-duet-'));
try{
  const path=join(dir,'state.json');
  for(let run=0;run<200;run++){
    /** @type {Record<string,unknown>} */
    const sessions={};
    for(const id of ['a','b','c','d']){
      if(random(8)===0)continue;
      // Mostly qualifying sessions, each with at most a few disqualifying fields.
      const odd=(value,other)=>random(8)?value:pick(other);
      sessions[id]={conversationId:odd(id,['other']),mainConversation:odd(true,[false,undefined]),
        updatedAt:now+odd(pick([0,-1000,-89000]),[-91000,-181000,-1900000,1000]),
        turnId:odd(pick(['t1','t2']),['',null]),event:odd('PreToolUse',['Stop']),
        state:odd(pick(['thinking','coding','wrench','running']),['idle','sweat']),
        modelSlug:odd(pick(['gemini-4-neon','claude-sonnet-5-5','gemini-3','claude-opus-5-5']),['gpt-5',undefined]),
        appDataDir:odd(pick([undefined,'/one']),['/two'])};
    }
    const stored={sessions};
    writeFileSync(path,JSON.stringify(stored));
    const conversationId=pick(['a','b','c',undefined]);
    const result=runtime.readParallelDuet(conversationId,now,path);
    pairs.push({stored,conversationId:conversationId??null,now,result:result?JSON.parse(result):[]});
  }
}finally{rmSync(dir,{recursive:true,force:true});}

const output=JSON.stringify({registry:registryOut,normalized,conversations,trackers,films,exhausted,pairs})+'\n',
  dest=join(root,'crates/gc-engine/tests/vectors/character.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('character vectors differ');console.log('character vectors OK');}else{writeFileSync(dest,output);console.log('wrote character vectors');}
