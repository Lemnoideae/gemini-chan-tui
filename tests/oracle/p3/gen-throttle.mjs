// Deterministic quote throttle timer script.
import {homedir} from 'node:os';
import {join,dirname} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(),'.gemini','config','plugins','gemini-chan');
if(JSON.parse(readFileSync(join(plugin,'package.json'),'utf8')).version!=='1.2.0')throw new Error('expected plugin 1.2.0');
const {createQuoteThrottle,bubbleRemaining}=await import(pathToFileURL(join(plugin,'desktop/quote-throttle.mjs')).href);
const actions=[{op:'offer',at:0,id:'a'},{op:'offer',at:100,id:'b'},{op:'offer',at:200,id:'c'},{op:'advance',at:4999},{op:'advance',at:5000},{op:'offer',at:5100,id:'d'},{op:'offer',at:5200,id:'e',interactive:true},{op:'offer',at:5300,id:'f',reject:true},{op:'advance',at:10200},{op:'reset',at:10300},{op:'offer',at:10300,id:'g',reject:true},{op:'offer',at:10301,id:'h'},{op:'offer',at:10302,id:'i'},{op:'discard',at:10400},{op:'advance',at:16000}];
let now=0,sequence=0;
/** @type {Map<number,{fn:()=>void,at:number}>} */ const timers=new Map();
/** @type {string[]} */ const shown=[];
let reject=false;
/** @param {{id:string}} quote */
function display(quote){shown.push(quote.id);return !reject;}
/** @param {()=>void} fn @param {number} ms */
function schedule(fn,ms){const id=++sequence;timers.set(id,{fn,at:now+ms});return id;}
/** @param {number} id */
function cancel(id){timers.delete(id);}
const throttle=createQuoteThrottle(display,{now:()=>now,schedule,cancel});
const rows=[];
for(const action of actions){now=action.at;const before=shown.length;reject=action.reject??false;
 if(action.op==='offer')throttle.offer({id:action.id,interactive:action.interactive??false});
 else if(action.op==='advance'){for(const [id,timer] of [...timers])if(timer.at<=now){timers.delete(id);timer.fn();}}
 else if(action.op==='reset')throttle.reset();else throttle.discardPending();
 rows.push({action,shown:shown.slice(before),deadline:timers.size?[...timers.values()][0].at:null});
}
const remaining=[[-1,0],[1,0],[5000,0],[5001,0],[10000,6000]].map(([expiry,at])=>({expiry,at,result:bubbleRemaining(expiry,at)}));
const output=JSON.stringify({rows,remaining},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/throttle.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('throttle vectors differ');console.log('throttle vectors OK');}else{writeFileSync(dest,output);console.log('wrote throttle vectors');}
