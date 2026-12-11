// Oracle for the upstream compaction tracker using producer-shaped summaries.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {createCompactionTracker}=await import(pathToFileURL(join(plugin,'scripts/context-engine.mjs')).href);
const scripts=[
 [null,{conversationId:'a',available:true,compactionCount:0,compactionSavedTokens:0},
  {conversationId:'a',available:true,compactionCount:1,compactionSavedTokens:1200},
  {conversationId:'a',available:true,compactionCount:1,compactionSavedTokens:1300},
  {conversationId:'a',available:true,compactionCount:3,compactionSavedTokens:800},
  {conversationId:'b',available:true,compactionCount:5,compactionSavedTokens:2000},
  {conversationId:'a',available:true,compactionCount:4,compactionSavedTokens:2500},
  {conversationId:'a',available:false,isEmpty:false,compactionCount:5,compactionSavedTokens:2600},
  {conversationId:'a',available:false,isEmpty:true,compactionCount:5,compactionSavedTokens:2600},
  {conversationId:'a',available:false,isEmpty:true,compactionCount:6,compactionSavedTokens:2700}],
 [{conversationId:'',available:true,compactionCount:0},
  {conversationId:'a',available:true,compactionCount:1.5},
  {conversationId:'a',available:true,compactionCount:9007199254740992},
  {conversationId:'a',available:true,compactionCount:-1,compactionSavedTokens:-1},
  {conversationId:'a',available:true,compactionCount:0,compactionSavedTokens:'120'},
  {conversationId:'a',available:true,compactionCount:1,compactionSavedTokens:90}]
];
const rows=scripts.map(inputs=>{const track=createCompactionTracker();return inputs.map(input=>({input,output:track(input)??null}));});
const output=JSON.stringify(rows,null,2)+'\n';const dest=join(root,'crates/gc-engine/tests/vectors/context-tracker.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('context tracker vectors differ');console.log('context tracker vectors OK');}else {writeFileSync(dest,output);console.log('wrote context tracker vectors');}
