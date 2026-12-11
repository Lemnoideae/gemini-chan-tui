// Filesystem-backed vectors for upstream foreground and hook selection.
import {dirname,join} from 'node:path';
import {tmpdir} from 'node:os';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const m=await import(pathToFileURL(join(plugin,'scripts/runtime-paths.mjs')).href);
const fixtures=[
 {active:{conversationId:'b',activatedAt:1,updatedAt:10000,appDataDir:'/tmp/host'},hook:{conversationId:'fallback'},now:12000},
 {active:{conversationId:null,explicitEmpty:true,activatedAt:1,updatedAt:10000,appDataDir:'relative'},hook:{conversationId:'fallback'},now:12000},
 {active:{conversationId:'b',activatedAt:1,updatedAt:10000},hook:{conversationId:'fallback'},now:15000},
 {active:{conversationId:'bad id',activatedAt:1,updatedAt:10000},hook:{conversationId:'fallback'},now:12000},
 {active:{conversationId:'b',activatedAt:1,updatedAt:13000},hook:{conversationId:'bad!'},now:12000},
 {active:null,hook:null,now:12000}
];
const storedCases=[
 {latestConversationId:'a',sessions:{a:{conversationId:'a',state:'coding',turnId:'t1',updatedAt:10000},b:{conversationId:'b',state:'idle',updatedAt:11000}}},
 {latestConversationId:'missing',sessions:{'11':{state:'idle',updatedAt:10000},'2':{state:'coding',updatedAt:10000},'bad id':{state:'coding',updatedAt:10001}}},
 {latestConversationId:null,conversationId:null,sessions:{'':{state:'idle',updatedAt:10000},x:{state:'coding',updatedAt:11000}}},
 {conversationId:'legacy',state:'coding',turnId:'t1',updatedAt:10000},
 {sessions:{old:{state:'coding',updatedAt:-1790000},future:{state:'coding',updatedAt:20000},recent:{state:'wrench',updatedAt:9999},stopped:{state:'coding',event:'Stop',updatedAt:10000}}},
 null
];
const tmp=mkdtempSync(join(tmpdir(),'gc-p3-runtime-'));const activePath=join(tmp,'active.json'),statePath=join(tmp,'state.json');
try {
 const conversations=fixtures.map(f=>{writeFileSync(activePath,JSON.stringify(f.active));const selected=m.readActiveConversation(activePath,f.hook,f.now);return {...f,selected:selected===undefined?{kind:'unspecified'}:selected===null?{kind:'empty'}:{kind:'id',id:selected},appData:m.readConversationAppData(activePath)??null};});
 const sessions=storedCases.map(stored=>{writeFileSync(statePath,JSON.stringify(stored));const now=10000;return {stored,now,count:m.countRunningHookSessions(stored,now),selections:[{kind:'unspecified'},{kind:'empty'},{kind:'id',id:'a'},{kind:'id',id:'missing'}].map(selection=>({...selection,output:m.readHookState(statePath,activePath,now,selection.kind==='empty'?null:selection.kind==='id'?selection.id:undefined)}))};});
 // An undefined requested ID reads the active path; make that path null for the default-session vectors above.
 const output=JSON.stringify({conversations,sessions},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/runtime-sources.json');
 if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('runtime source vectors differ');console.log('runtime source vectors OK');}else{writeFileSync(dest,output);console.log('wrote runtime source vectors');}
} finally {rmSync(tmp,{recursive:true,force:true});}
