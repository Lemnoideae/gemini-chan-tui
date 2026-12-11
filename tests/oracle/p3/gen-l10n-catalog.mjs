// Enumerate local translation outputs without modifying the frozen source tree.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
let source=readFileSync(join(root,'src/i18n-ko.mjs'),'utf8');
for(const name of ['paths','player-name']) source=source.replace(`'./${name}.mjs'`,JSON.stringify(pathToFileURL(join(root,'src',`${name}.mjs`)).href));
source+='\nexport const testTuiKeys=Object.keys(TUI_UI_COPY); export const testKoKeys=Object.keys(KO_UI_COPY);';
const m=await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'));
const langs=['ko','en','ja','zh','zh-TW'];
const keys=[...new Set([...m.testTuiKeys,...m.testKoKeys])];
const translations=Object.fromEntries(keys.map(key=>[key,Object.fromEntries(langs.map(lang=>[lang,m.t(lang,key)]))]));
const actions=m.KO_ACTION_COPY;
const tests=[];
for(const lang of langs) for(const key of [...keys,'unknown {x}','Resets in {time}'])for(const values of [{},{x:'XX',time:'3m'},{x:null,time:0}]) tests.push({lang,key,values,result:m.t(lang,key,values)});
process.env.TZ='UTC';
const actionTests=[];
for(const lang of langs)for(const id of [...Object.keys(actions),'missing'])for(const now of [1704067200000,1704110400000])actionTests.push({lang,id,now,result:m.actionLabel(lang,{id,label:'fallback'},now)});
const quotaTests=[];
for(const lang of langs)for(const value of ['','Other','Claude & GPT · Weekly','Gemini · 5h'])quotaTests.push({lang,value,result:m.quotaName(lang,value)});
const poolTests=[];
for(const lang of langs)for(const value of ['gemini:weekly','gemini:5h','claude:weekly','claude:5h','other'])poolTests.push({lang,value,result:m.quotaPoolLabel(lang,value)});
const skinTests=[];
for(const lang of langs)for(const skin of [{id:'auto',name:'auto'},{id:'default',name:'default'},{id:'pajamas',name:'Pajamas',names:{ja:'パジャマ'}},{id:'other',name:'Basic',names:{ko:'기본',en:'',ja:'標準'}}])skinTests.push({lang,skin,result:m.skinLabel(lang,skin)});
const vectors=join(root,'crates/gc-engine/tests/vectors');
for(const [name,data] of [['l10n-catalog.json',{translations,actions,tuiKeys:Object.fromEntries(m.testTuiKeys.map(/** @param {string} key */ key=>[key,true])),koKeys:Object.fromEntries(m.testKoKeys.map(/** @param {string} key */ key=>[key,true]))}],['l10n-catalog-tests.json',{tests,actionTests,quotaTests,poolTests,skinTests}]]) {
 const output=JSON.stringify(data,null,2)+'\n',dest=join(vectors,/** @type {string} */ (name));
 if(process.argv.includes('--check')) {if(readFileSync(dest,'utf8')!==output)throw new Error(`${name} differs`);} else writeFileSync(dest,output);
}
console.log('l10n catalog '+(process.argv.includes('--check')?'OK':'written'));
