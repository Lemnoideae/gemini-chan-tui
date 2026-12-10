import {readFileSync, writeFileSync} from 'node:fs';
import {homedir} from 'node:os';
import {dirname, join} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '../../..');
const plugin = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini/config/plugins/gemini-chan');
const version = JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version;
if (version !== '1.2.0') throw new Error('upstream plugin version drift');
const source = readFileSync(join(repo,'src/state.mjs'),'utf8');
if (!source.includes('readJson(paths.tuiConfigPath) || {}') || !source.includes('{ ...savedConfig, ...persisted, scale: persistedScale, skin: persistedSkin }')) throw new Error('TUI merge drift');
if (!readFileSync(join(repo,'bin/statusline-bridge.mjs'),'utf8').includes('{ updatedAt: Date.now(), ...payload }')) throw new Error('telemetry merge drift');
process.env.GEMINI_CHAN_PLUGIN_DIR = plugin;
const {OVERLAY_DEFAULTS,validateOverlayPatch} = await import(pathToFileURL(join(repo,'src/overlay-bridge.mjs')).href);
let seed = 0x6733ab21;
function next() {seed=(Math.imul(seed,1664525)+1013904223)>>>0; return seed;}
/** @template T @param {T[]} a @returns {T} */
function pick(a) {return a[next()%a.length];}
/** @type {Record<string,object>} */
const base = {
  TuiConfig:{skin:'auto',configVersion:1,renderer:'kitty',scale:'1x',language:'en',playerName:'Player',petCount:1,showBubble:true,quietBubbles:false,autoMode:true,pinned:null},
  OverlayConfig:{size:220,anchor:'bottom-right',marginX:24,marginY:24,layer:'top',showBubble:true,ctxPos:null},
  HookHint:{version:1,activeConversationId:'conv',updatedAt:123,conversations:{conv:{event:'tool',tool:'read',phase:null,category:'work',updatedAt:123,fullyIdle:false,backgroundTasksActive:false,backgroundStartedAt:null,tasksDirHint:null}}},
  Telemetry:{updatedAt:123,conversation_id:'conv',agent_state:'working',model:{id:'m',display_name:'Model'},context_window:{context_window_size:100},quota:{pool:{remaining_fraction:.5}}},
  HookState:{latestConversationId:'conv',sessions:{conv:{event:'tool',state:'working',updatedAt:123}}},
  RoutineGreetings:{desktop:{morning:['2026-01-02'],late_night:[]},sidecar:{morning:[]}},
  QuotaSnapshot:{quota:{available:true,windows:{pool:{fraction:.5,resetTime:null}}},quotaUpdatedAt:123,updatedAt:124},
  CustomQuotes:{states:{idle:['hello']},ambient:['hello'],languages:{en:{states:{idle:['hey']}}}}
};
/** @type {{file:string,text:string,expected:string}[]} */
const roundtrip=[];
for (const [file, template] of Object.entries(base)) for (let i=0;i<5;i++) {
  const value={...template, extra:i, '12':i, '2':'integer-key', unicode:'Player 😀\u2028', numeric:[1e21,1e-7,0.125], nested:{z:[true,null,{k:'x'}]}};
  let text=JSON.stringify(value); if (i===1) text=text.replace('"extra":1','"extra":-0');
  roundtrip.push({file,text,expected:JSON.stringify(JSON.parse(text)) + (['TuiConfig','OverlayConfig','HookHint','Telemetry'].includes(file)?'\n':'')});
}
/** @type {{raw:unknown,current:object,expected:string}[]} */
const validate=[];
const scalars=[-10000,-600.5,-600,-2.5,-0.5,-0.4,0,0.49999999999999994,119.5,120,479.5,480,10000,10000.5,20000, true, false, null, '120', [], {}];
const modes=['always','click','hidden','bad',null,true];
const positions=[null,{},[],{marginX:-2.5,marginY:-0.4},{marginX:10000.5,marginY:-600.5},{marginX:'3',marginY:5}];
for(let i=0;i<420;i++) {
  const raw = i<20 ? pick([null,false,1,'abc',[],{}]) : {size:pick(scalars),marginX:pick(scalars),marginY:pick(scalars),anchor:pick(['top-left','bottom-right','bad',null]),layer:pick(['top','overlay','bad']),shadow:pick(['soft','strong','bad']),ctxReadout:pick(['percent','tokens','bad']),ctxPos:pick(positions),quotaPos:pick(positions),showCharacter:pick([true,false,1]),showBubble:pick([true,false,null]),alwaysShow:pick([true,false,'x']),ctxRingDisplay:pick(modes),quotaRingDisplay:pick(modes),showCtx:pick([true,false,3]),showQuota:pick([true,false,null])};
  const current={ctxRingDisplay:pick(['click','always','hidden']),quotaRingDisplay:pick(['click','always','hidden'])};
  validate.push({raw,current,expected:JSON.stringify(validateOverlayPatch(raw,current))});
}
/** @type {{sources:unknown[],expected:string}[]} */ const spread=[];
/** @type {{saved:unknown,persisted:object,scale:unknown,skin:unknown,expected:string}[]} */ const tui=[];
/** @type {{raw:unknown,expected:string}[]} */ const saved=[];
/** @type {{saved:object,patch:object,expected:string}[]} */ const apply=[];
/** @type {{saved:object,expected:string}[]} */ const reset=[];
/** @type {{updatedAt:number,payload:object,expected:string}[]} */ const telemetry=[];
const sources=[null,false,0,'','abc','한é',[1,2],{'2':'two','0':'zero',scale:'old',skin:'old',x:1}, {marginX:999,ctxPos:{marginX:2,marginY:3},unknown:'😀'}];
for(let i=0;i<80;i++) {
  const raw=sources[i%sources.length]; const persisted={'12':'twelve',x:i,scale:'other'}; const scale=i%2?'auto':null; const skin=i%2?'auto':'default';
  const a= /** @type {Record<string,unknown>} */ (/** @type {unknown} */ (raw));
  const b= /** @type {Record<string,unknown>} */ (/** @type {unknown} */ (sources[Math.floor(i/sources.length)%sources.length]));
  spread.push({sources:[raw,b],expected:JSON.stringify({...a,...b})});
  const savedForSpread = /** @type {Record<string, unknown>} */ (/** @type {unknown} */ (raw || {}));
  tui.push({saved:raw,persisted,scale,skin,expected:JSON.stringify({...savedForSpread,...persisted,scale,skin})});
  const preserved=raw && typeof raw==='object' && !Array.isArray(raw)?raw:{};
  saved.push({raw,expected:JSON.stringify({...preserved,...OVERLAY_DEFAULTS,...validateOverlayPatch(raw)})});
  const old={'10':'index',marginX:i,extra:'😀',...(i%2?{ctxPos:null}: {})};
  const patch=i%2?{marginX:-1,showBubble:false}:{quotaPos:null,extra:'new'};
  apply.push({saved:old,patch,expected:JSON.stringify({...old,...patch})});
  reset.push({saved:old,expected:JSON.stringify({...old,marginX:OVERLAY_DEFAULTS.marginX,marginY:OVERLAY_DEFAULTS.marginY,ctxPos:null,quotaPos:null})});
  const payload=i%2?{'3':'three',updatedAt:456,agent_state:'working'}:{'1':'one',model:{id:'m'}};
  telemetry.push({updatedAt:123+i,payload,expected:JSON.stringify({updatedAt:123+i,...payload})});
}
const output=JSON.stringify({pluginVersion:version,roundtrip,spread,validate,tui,saved,apply,reset,telemetry},null,2)+'\n';
const dest=process.argv.includes('--output')?process.argv[process.argv.indexOf('--output')+1]:join(repo,'crates/gc-core/tests/vectors/runtime.json');
if(process.argv.includes('--check')) {if(readFileSync(dest,'utf8')!==output) throw new Error('runtime vectors differ'); console.log('runtime vectors OK');} else {writeFileSync(dest,output);console.log('wrote runtime vectors');}
