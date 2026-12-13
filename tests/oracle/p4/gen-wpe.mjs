// Node differential vectors for the P4 gestures: mouse zones, gesture machine and wheel gate.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';

const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const tui=await import(pathToFileURL(join(root,'src','tui.mjs')).href);

let seed=0x5eed;
/** @param {number} n */
const rand=n=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return (seed>>>8)%n;};
/** @template T @param {T[]} list @returns {T} */
const pick=list=>list[rand(list.length)];

const sizes=[[20,4],[40,8],[40,12],[40,18],[80,24],[80,40]];
const zones=sizes.map(([cols,rows])=>{
  const layout=tui.computeLayout(cols,rows);
  return {cols,rows,zones:Array.from({length:rows+4},(_,row)=>tui.resolveMouseZone(row,layout))};
});

const scripts=Array.from({length:120},()=>{
  const [cols,rows]=pick(sizes),layout=tui.computeLayout(cols,rows),gesture=tui.createMouseGestureController();
  const points=[[1,1],[2,1],[3,3],[4,layout.spriteStartRow],[5,layout.spriteStartRow+1],[6,rows],[7,rows+2]];
  const steps=Array.from({length:40},()=>{
    if(rand(12)===0)return {event:null,out:gesture.reset(),phase:gesture.getState().phase};
    const button=pick(['left','left','left','right','middle','wheel_up','wheel_down']);
    const kind=button.startsWith('wheel')?'wheel':pick(['press','drag','drag','release']);
    const [col,row]=pick(points);
    const event={type:'mouse',button,kind,col,row,shift:false,alt:false,ctrl:false};
    return {event,out:gesture.handleEvent(event,layout),phase:gesture.getState().phase};
  });
  return {cols,rows,steps};
});

const wheel=Array.from({length:100},()=>{
  const gate=tui.createWheelGate();
  let now=0;
  return Array.from({length:30},()=>{
    now+=pick([0,1,100,149,150,151,400]);
    const target=pick(['scale','quota']),button=pick(['wheel_up','wheel_down']);
    return {target,button,now,out:gate.accept(target,button,now)};
  });
});

const output=JSON.stringify({zones,scripts,wheel})+'\n';
const path=join(root,'crates/gc-tui/tests/vectors/gesture.json');
if(process.argv.includes('--check')){
  if(readFileSync(path,'utf8')!==output)throw new Error('gesture vectors differ');
  console.log('P4 WP-E vectors OK');
}else{
  mkdirSync(dirname(path),{recursive:true});
  writeFileSync(path,output);
  console.log('wrote P4 WP-E vectors');
}
