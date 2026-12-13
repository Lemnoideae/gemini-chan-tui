// Exercise the original configuration persistence closures using deterministic virtual timers.
import {tmpdir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync,mkdirSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const temp=mkdtempSync(join(tmpdir(),'gc-config-persist-'));
try {
 const source=readFileSync(join(root,'src/state.mjs'),'utf8');
 /** @param {string} name */
 function body(name){const start=source.indexOf(`function ${name}(`);const end=source.indexOf('\n  }',start);if(start<0||end<0)throw new Error(`missing ${name}`);return source.slice(start,end+4);}
 const {writeJsonAtomic}=await import(pathToFileURL(join(root,'src/paths.mjs')).href);
 const saved={unknown:'keep',transitionMode:'immediate',skin:'old',scale:'2x'};
 const initial={configVersion:2,skin:'temp',scale:'6x',transitionMode:'loop-end',petCount:1,language:'ko'};
 const paths={tuiConfigPath:join(temp,'nested/config.json')};const bad=join(temp,'block');writeFileSync(bad,'x');mkdirSync(join(temp,'target-dir'));
 let now=0,calls=0;
 /** @type {{at:number,fn:()=>void,unref:()=>void}|null} */
 let timer=null;
 /** @returns {{at:number,fn:()=>void,unref:()=>void}|null} */
 const getTimer=()=>timer;
 /** @param {()=>void} fn @param {number} delay */const setTimeoutFake=(fn,delay)=>{timer={at:now+delay,fn,unref(){}};return timer;};
 /** @param {unknown} handle */const clearTimeoutFake=handle=>{if(timer===handle)timer=null;};
 const original=Math.random;Math.random=()=>{calls++;return 0.25;};
 try {
  const make=`(()=>{const config=initial;let persistedScale='2x',persistedSkin='old',persistTimer=null;${body('persistConfig')}\n${body('schedulePersist')}\n${body('flushPersist')}\nreturn {config,schedulePersist,persistConfig,flushPersist,setScale(v){persistedScale=v},setSkin(v){persistedSkin=v}}})()`;
  const state=runInNewContext(make,{initial:{...initial},savedConfig:saved,paths,writeJsonAtomic,setTimeout:setTimeoutFake,clearTimeout:clearTimeoutFake});
  /** @type {Array<{op:string,key?:string,value?:string|number,now?:number}>} */
  const steps=[{op:'schedule'}, {op:'advance',now:499}, {op:'set',key:'petCount',value:2}, {op:'schedule'}, {op:'advance',now:998}, {op:'advance',now:999},
   {op:'set',key:'skin',value:'new'}, {op:'skin',value:'new'}, {op:'schedule'}, {op:'persist'}, {op:'advance',now:2000},
   {op:'set',key:'scale',value:'3x'}, {op:'scale',value:'3x'}, {op:'schedule'}, {op:'flush'}, {op:'flush'},
   {op:'path',value:'block/file'}, {op:'persist'}, {op:'path',value:'target-dir'}, {op:'persist'},
   {op:'path',value:'nested/config.json'}, {op:'schedule'}, {op:'advance',now:2500}];
  for(const step of steps){switch(step.op){case 'schedule':state.schedulePersist();break;case 'persist':state.persistConfig();break;case 'flush':state.flushPersist();break;case 'set':state.config[/** @type {string} */ (step.key)]=step.value;break;case 'skin':state.setSkin(step.value);break;case 'scale':state.setScale(step.value);break;case 'path':paths.tuiConfigPath=join(temp,/** @type {string} */ (step.value));break;case 'advance':now=/** @type {number} */ (step.now);{const expired=getTimer();if(expired&&expired.at<=now){timer=null;expired.fn();}}break;default:throw new Error('bad op');}
   let contents=null;try{contents=readFileSync(join(temp,'nested/config.json'),'utf8');}catch{}Object.assign(step,{result:{contents,pending:timer!==null,calls}});
  }
  const output=JSON.stringify({saved,initial,steps},null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/config-persist.json');
  if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('config persistence vectors differ');console.log('config persistence vectors OK');}else{writeFileSync(dest,output);console.log('wrote config persistence vectors');}
 }finally{Math.random=original;}
}finally{rmSync(temp,{recursive:true,force:true});}
