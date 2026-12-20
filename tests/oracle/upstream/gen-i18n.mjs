import {expectPluginVersion, pluginPath} from './plugin-path.mjs';
// Enumerate the upstream catalog through its public functions to form test vectors.
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=pluginPath();
expectPluginVersion(plugin);
// Enumerate private keys locally; store only public function results, not source text.
const source=readFileSync(join(plugin,'sidecars/gemini_chan/i18n.mjs'),'utf8');
const moduleUrl='data:text/javascript;base64,'+Buffer.from(source+'\nexport const testKeys=Object.keys(copy); export const testActionKeys=Object.keys(actionCopy);').toString('base64');
const m=await import(moduleUrl);
const languages=['en','zh','ja','zh-TW'];
/** @type {string[]} */ const keys=m.testKeys;
/** @type {string[]} */ const actionKeys=m.testActionKeys;
// Upstream strings for features that are not ported yet.
const unported=new Set([
 "API-equivalent value",
 "This conversation",
 "Switch API period to {period}",
 "Current cycle",
 "Cycle · {pool}",
 "Cache saved",
 "Saved {amount}",
 "{tokens} cache hit",
 "{pool} cycle · {count} chats",
 "{pool} cycle · 1 chat",
 "Conversation total · API list-price estimate",
 "Uses recorded tokens. Fees such as cache storage are excluded.",
 "Uncached input",
 "Cache saved {amount} · {tokens} tokens hit",
 "Cache hits {tokens} tokens",
 "Cache details unavailable",
 "Cache hits",
 "Cache writes",
 "Output tokens",
 "Total tokens",
 "Estimated cache read value",
 "With reads at full input price",
 "Last call cache hit {percent}% ({tokens})",
 "Some model calls have no list price",
 "Hide Claude-chan",
 "Character",
 "Automatic",
 "Color Theme",
 "Native",
 "Aurora",
 "Sakura",
 "Show all model quotas",
 "Auto-Start with Antigravity",
 "Weekly quota segments",
 "Off",
 "Weekly days",
 "Custom segments",
 "Mon",
 "Monday",
 "Tue",
 "Tuesday",
 "Wed",
 "Wednesday",
 "Thu",
 "Thursday",
 "Fri",
 "Friday",
 "Sat",
 "Saturday",
 "Sun",
 "Sunday",
 "Segments",
 "Today’s floor: keep {percent} for 1 more day",
 "Today’s floor: keep {percent} for {days} more days",
 "Today +{percent}%",
 "Over −{percent}%"]);
const translations=Object.fromEntries(keys.filter(key=>!unported.has(key)).map(key=>[key,Object.fromEntries(languages.map(lang=>[lang,m.t(lang,key)]))]));
const actions=Object.fromEntries(actionKeys.map(id=>[id,Object.fromEntries(languages.map(lang=>[lang,m.actionLabel(lang,{id,label:'fallback'})]))]));
const cases=[];
for(const lang of [...languages,'ko'])for(const key of ['Resets in {time}','{count} active','untranslated {x}'])for(const values of [{},{time:'3h',count:0,x:'X'},{time:null,count:false,x:'{count}'}])cases.push({lang,key,values,result:m.t(lang,key,values)});
const names=[];for(const lang of [...languages,'ko'])for(const name of ['Gemini · 5h','Claude & GPT · Weekly','Other · Weekly','Other · 5h','Other'])names.push({lang,name,result:m.quotaName(lang,name)});
const contexts=[];for(const lang of [...languages,'ko'])for(const context of [null,{}, {details:[]},{details:['12k']},{details:[0]},{details:[true]}])contexts.push({lang,context,result:m.contextTooltip(lang,context)});
const output=JSON.stringify({translations,actions,cases,names,contexts},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/i18n.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('i18n vectors differ');console.log('i18n vectors OK');}else{writeFileSync(dest,output);console.log('wrote i18n vectors');}
