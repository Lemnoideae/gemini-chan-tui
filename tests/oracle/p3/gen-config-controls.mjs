// Extract the original companion configuration actions and run them with stubbed rendering.
import {homedir,tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR||join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const temp=mkdtempSync(join(tmpdir(),'gc-config-controls-'));process.env.GEMINI_CHAN_PLUGIN_DIR=plugin;process.env.GEMINI_CHAN_DATA_DIR=join(temp,'data');process.env.GEMINI_CHAN_CACHE_DIR=join(temp,'cache');
try {
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name */function body(name){const start=source.indexOf(`function ${name}(`);const end=source.indexOf('\n  }',start);if(start<0||end<0)throw new Error(`missing ${name}`);return source.slice(start,end+4);}
 const {isSkinSelection}=await import(pathToFileURL(join(root,'src/frames.mjs')).href);
 const {SCALE_MODES,normalizeScale}=await import(pathToFileURL(join(root,'src/sprite-geometry.mjs')).href);
 const {SUPPORTED_LANGS}=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
 const {isQuotaSelection,quotaEntries}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota.mjs')).href);
 const initial={skin:'temp',scale:'6x',renderer:'kitty',language:'en',showBubble:true,quotaSelection:null};const packs=['pajamas','sun'];
 const preamble=`(()=>{const config=initial;let persistedScale='2x',persistedSkin='auto',lastActivity=0,lastTickNow=0,pendingPose=null,pendingFrameKey=null,pendingFramePaths=[],activeSkinId='default',manualHold=null,poppedPoseBubble=null,poseBubble=null,manualBubble=null,eventBubble=null,currentPose='idle',available=[],effects=[];const skinPacks=new Map(packs.map(x=>[x,{}])),availableSkins=packs.map(id=>({id,name:id}));const applyActiveSkin=()=>effects.push('skin'),persistConfig=()=>effects.push('persist'),schedulePersist=()=>effects.push('schedule'),refreshPoseBubble=()=>{},showBubble=()=>{},skinLabel=(_lang,entry)=>entry.name,refreshFiles=()=>{},resolveQuotaInfo=()=>({pools:available.map(id=>({id}))});${['setSkin','setLanguage','setQuotaSelection','cycleQuotaPool','handleAction'].map(body).join('\n')}\nreturn {run(step){effects=[];let result;if(step.op==='action')result=handleAction(step.value,100);else if(step.op==='skin')result=setSkin(step.value,100);else if(step.op==='language')result=setLanguage(step.value,100);else if(step.op==='quota')result=setQuotaSelection(step.value,100);else if(step.op==='cycleQuota')result=cycleQuotaPool(step.value,100);else if(step.op==='available'){available=step.value;result=null;}return {result,config:{...config},persistedScale,persistedSkin,effects};}}})()`;
 const state=runInNewContext(preamble,{initial:{...initial},packs,isSkinSelection,SCALE_MODES,normalizeScale,SUPPORTED_LANGS,isQuotaSelection,quotaEntries});
 const steps=[{op:'action',value:'scale_up'},{op:'action',value:'scale_down'},{op:'action',value:'scale_down'},{op:'action',value:'cycle_scale'},{op:'action',value:'set_scale_auto'},{op:'action',value:'scale_down'},{op:'action',value:'set_scale_4x'},{op:'action',value:'toggle_renderer'},
  {op:'skin',value:'unknown'},{op:'skin',value:'Bad!'},{op:'skin',value:'pajamas'},{op:'action',value:'cycle_skin'},{op:'action',value:'cycle_skin'},
  {op:'language',value:'invalid'},{op:'language',value:'ko'},{op:'action',value:'cycle_language'},{op:'action',value:'toggle_bubbles'},
  {op:'quota',value:'not-present'},{op:'quota',value:'gemini:weekly'},{op:'available',value:['custom:z','claude:5h','gemini:weekly']},{op:'quota',value:'custom:z'},{op:'cycleQuota',value:1},{op:'cycleQuota',value:-1},{op:'available',value:[]},{op:'cycleQuota',value:1},{op:'quota',value:null}];
 for(const step of steps)Object.assign(step,{result:state.run(step)});
 const output=JSON.stringify({initial,packs,steps},null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/config-controls.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('config controls vectors differ');console.log('config controls vectors OK');}else{writeFileSync(dest,output);console.log('wrote config controls vectors');}
}finally{rmSync(temp,{recursive:true,force:true});}
