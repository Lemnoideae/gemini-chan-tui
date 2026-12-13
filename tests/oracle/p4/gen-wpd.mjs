// Node differential vectors for the P4 renderers and chrome.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
process.env.TZ='UTC';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
/** @param {string} name @returns {Promise<any>} */
const load=name=>import(pathToFileURL(join(root,'src',name)).href);
const kittyModule=await load('render-kitty.mjs'),half=await load('render-halfblock.mjs'),tui=await load('tui.mjs'),
  i18n=await load('i18n-ko.mjs'),picker=await load('pose-picker.mjs'),text=await load('text.mjs');

let seed=0x5eed;
/** @param {number} n */
const rand=n=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return (seed>>>8)%n;};
/** @template T @param {T[]} list @returns {T} */
const pick=list=>list[rand(list.length)];

// kitty: virtual files whose bytes depend only on the path and size
/** @param {string} path @param {number} size */
const content=(path,size)=>Buffer.from(Array.from({length:size},(_,i)=>(i*31+path.length*7+path.charCodeAt(path.length-1))%256));
/** @type {Record<string,number>} */
const sizes={'/big':9500,'/edge3072':3072,'/edge3073':3073,'/empty':0};
for(let i=0;i<80;i++)sizes[`/f${i}`]=1+(i%5);
/** @param {number} maxImages @param {any[]} ops */
function kittyScript(maxImages,ops){
  const kitty=kittyModule.createKittyRenderer({maxImages,readFile:(/** @type {string} */p)=>content(p,sizes[p])});
  return {maxImages,steps:ops.map(op=>{
    let out;
    if(op.op==='preload')out=kitty.preloadFrame(op.path,{pin:op.pin});
    else if(op.op==='render')out=kitty.renderFrame(op.path,op.box,op.options);
    else if(op.op==='clear')out=kitty.clearPlacements();
    else if(op.op==='reset')out=kitty.resetCache();
    else if(op.op==='invalidate')out=kitty.invalidateImageId(op.id);
    else out=kitty.shrinkBudget();
    return {op,out,activeId:kitty.activeId,count:kitty.cachedCount,max:kitty.maxImages,cached:op.path?kitty.isCached(op.path):null};
  })};
}
const box={row:6,col:1,cols:40,rows:12};
/** @param {string} path @param {any} [layout] @param {any} [area] @param {boolean} [forcePlace] */
const render=(path,layout=null,area=box,forcePlace=false)=>({op:'render',path,box:area,options:{forcePlace,layout}});
const layouts=[null,{},{align:'right',clipRightRatio:0.45,srcWidth:392,srcHeight:252},{scale:'3x',srcWidth:192,srcHeight:208},
  {scale:'6x',anchor:{col:2,row:3}},{scale:'1x',anchor:{col:300,row:300}},{clipRightRatio:5},{anchor:{col:10.5,row:4.5}}];
const names=Object.keys(sizes).slice(4,12);
const kittyScripts=[
  kittyScript(128,[render('/big'),render('/big'),render('/edge3072'),render('/edge3073'),render('/empty'),render('/big',null,box,true),
    render('/big',{scale:'2x'}),render('/big',{scale:'1x',anchor:{col:300,row:300}}),render('/big',{scale:'1x',anchor:{col:300,row:300}}),{op:'clear'},{op:'reset'},render('/big')]),
  kittyScript(4,[{op:'preload',path:'/f0',pin:true},{op:'preload',path:'/f1',pin:true},render('/f2'),render('/f3'),render('/f4'),render('/f3'),render('/f5'),
    {op:'preload',path:'/f6',pin:true},{op:'preload',path:'/f7',pin:true},{op:'preload',path:'/f8',pin:true},{op:'preload',path:'/f9',pin:false},
    {op:'invalidate',id:2},{op:'invalidate',id:999},render('/f8'),{op:'invalidate',id:10},render('/f8'),{op:'shrink'}]),
  kittyScript(70,[...Array.from({length:70},(_,i)=>({op:'preload',path:`/f${i}`,pin:i<3})),render('/f10'),{op:'shrink'},{op:'shrink'},{op:'preload',path:'/f75',pin:false}]),
  kittyScript(2,Array.from({length:500},()=>pick([
    ()=>({op:'preload',path:pick(names),pin:rand(3)===0}),()=>render(pick(names),pick(layouts),{row:1+rand(5),col:1+rand(5),cols:rand(50),rows:rand(20)},rand(5)===0),
    ()=>render(pick(names),pick(layouts)),()=>({op:'clear'}),()=>({op:'invalidate',id:rand(200)}),()=>rand(10)?render(pick(names)):{op:'reset'}])()))
];
const lookahead=[];
/** @param {number} n @param {string} prefix */
const clip=(n,prefix)=>Array.from({length:n},(_,i)=>`/f${i+(prefix==='p'?40:0)}`);
for(const [len,index,pending,pendingLen] of [[0,0,true,8],[1,0,true,8],[1,0,false,8],[5,3,false,0],[5,4,true,3],[30,0,true,8],[30,19,true,8],[30,20,true,8],[30,29,true,8],[12,11,true,0],[3,7,true,4]]){
  const snap={framePaths:clip(Number(len),'c'),frameIndex:index,pendingPose:pending?'done':null,pendingFramePaths:clip(Number(pendingLen),'p')};
  const kitty=kittyModule.createKittyRenderer({readFile:(/** @type {string} */p)=>content(p,sizes[p])});
  lookahead.push({snap,outs:Array.from({length:16},()=>tui.preloadPoseLookahead(snap,kitty))});
}

// halfblock
/** @param {number} width @param {number} height @param {(x:number,y:number)=>number[]} pixel */
const frame=(width,height,pixel)=>({width,height,data:Buffer.from(Array.from({length:width*height},(_,i)=>pixel(i%width,Math.floor(i/width))).flat())});
const frames=[
  frame(4,4,()=>[0,0,0,0]),frame(4,4,(_x,y)=>y%2?[0,0,0,0]:[10,20,30,255]),frame(4,4,(_x,y)=>y%2?[200,100,50,255]:[0,0,0,0]),
  frame(4,4,(x,y)=>[x*60,y*60,128,255]),frame(4,2,(x,y)=>[255,128,0,x<2?39:40+y]),
  frame(9,7,(x,y)=>[x*28,y*36,(x+y)*15,pick([0,39,40,128,255])]),
  frame(48,52,(x,y)=>(x-24)**2+(y-26)**2<400?[x*5,y*4,200,255]:[0,0,0,(x+y)%80]),
  frame(17,23,()=>[rand(256),rand(256),rand(256),rand(256)])
];
const halfLayouts=[null,{},{align:'right'},{clipRightRatio:0.45},{clipRightRatio:0.45,align:'right'},{scale:'1x'},{scale:'3x'},{srcWidth:96,srcHeight:104},
  {scale:'1x',anchor:{col:-2,row:-1}},{scale:'1x',anchor:{col:11,row:5}},{scale:'1x',anchor:{col:100,row:100}},{anchor:{col:2,row:2}}];
/** @type {any[]} */
const halfCases=[];
/** @param {number} f @param {number} cols @param {number} rows @param {any} layout */
const halfCase=(f,cols,rows,layout)=>halfCases.push({f,cols,rows,layout,out:half.renderHalfblock(frames[f],cols,rows,layout)});
for(let f=0;f<frames.length;f++){halfCase(f,4,2,null);halfCase(f,12,6,halfLayouts[f%halfLayouts.length]);}
for(const layout of halfLayouts){halfCase(6,12,6,layout);halfCase(3,7,3,layout);}
for(let n=0;n<120;n++)halfCase(rand(frames.length),rand(20),rand(9),pick(halfLayouts));
const halfVectors={frames:frames.map(f=>({width:f.width,height:f.height,rgba:[...f.data]})),cases:halfCases};

// chrome
const languages=['ko','en','ja','zh','zh-TW'];
/** @param {any} [over] */
const snapshot=(over={})=>({
  pose:'idle',poseLabel:'대기 중',activeSkinId:'default',action:{id:'idle',icon:'·'},bubble:{text:'안녕하세요! 오늘도 같이 힘내 봐요 ✨ supercalifragilistic',style:'speech'},
  isAgentWorking:false,context:null,quota:{available:false},toy:{kind:null},modelName:'Gemini 3 Pro',tool:null,antigravityRunning:true,
  ...over,
  config:{language:'ko',showBubble:true,autoMode:true,renderer:'kitty',scale:'auto',petCount:7,...(over.config||{})}
});
/** @param {any} snap */
const withT=snap=>({...snap,t:(/** @type {string} */key,/** @type {any} */values)=>i18n.t(snap.config.language,key,values)});
const layoutRows=[0,1,6,7,8,11,12,17,18,24,40];
const layoutVectors=layoutRows.flatMap(rows=>[0,1,40,80].map(cols=>({cols,rows,out:tui.computeLayout(cols,rows)})));
const poses=['error','petting','pet_nuzzle','low_quota','quota_half','done','proud','spin','reset_hype','magic','sweat','dangling','pout_turn','coding','holo_desk','wrench','thinking','brainstorm','idle'];
const colors=poses.flatMap(pose=>[null,'love','thought','burst','speech'].map(style=>({pose,style,out:tui.stateBorderColor(pose,style??undefined)})));
const xterm=Array.from({length:256},(_,i)=>tui.xterm256ToRgb(i));
/** @type {any[]} */
const bubbles=[];
/** @param {any} snap @param {number} cols @param {any} [nameEdit] @param {number|null} [now] */
const bubble=(snap,cols,nameEdit=null,now=null)=>bubbles.push({snap,cols,nameEdit,now,out:tui.formatBubbleBox(withT(snap),cols,nameEdit,now)});
for(const language of languages){
  for(const cols of [1,4,5,6,9,20,41,80]){
    bubble(snapshot({config:{language}}),cols);
    bubble(snapshot({config:{language},bubble:null}),cols);
    bubble(snapshot({config:{language,showBubble:false}}),cols);
    for(const draft of ['','민지','아주아주아주아주긴이름입니다']) bubble(snapshot({config:{language}}),cols,{active:true,draft});
  }
}
for(const now of [0,32,33,66,1399,1400,2799,2800,123456789.5,-50,1785000000123]){
  for(const cols of [6,13,40])bubble(snapshot({isAgentWorking:true,pose:pick(['coding','thinking','idle','petting'])}),cols,null,now);
  bubble(snapshot({isAgentWorking:true,pose:'error'}),30,null,now);
  bubble(snapshot(),30,null,now);
}
const headers=[];
const headerSnaps=[];
for(const renderer of ['kitty','halfblock'])for(const autoMode of [true,false])for(const toy of [null,'feather','yarn'])
  headerSnaps.push(snapshot({toy:{kind:toy},activeSkinId:toy==='yarn'?'pajamas':'default',action:toy?{icon:'⌨'}:null,config:{renderer,autoMode,scale:pick(['auto','2x','6x']),language:pick(languages)}}));
for(const snap of headerSnaps)for(const cols of [1,10,20,24,28,32,36,40,44,48,56,80])for(const mouse of [true,false])
  headers.push({snap,cols,mouse,text:tui.formatHeader(snap,cols,false,mouse),regions:tui.computeHeaderHitRegions(snap,cols,false,mouse)});
const metrics=[];
const metricSnaps=languages.flatMap(language=>[
  snapshot({config:{language}}),
  snapshot({config:{language,petCount:1234},tool:'run_command',modelName:'아주 긴 모델 이름 Gemini 3 Pro Preview (Thinking)',
    context:{available:true,percent:42,usedText:'420k',limitText:'1M',cacheHitPct:88},quota:{available:true,stale:false,selected:{id:'gemini:5h',percent:73,countdown:'2h 10m'}}}),
  snapshot({config:{language},context:{available:true,percent:91.5,usedText:'915k',limitText:'1M',cacheHitPct:null},quota:{available:true,stale:true,selected:{id:'claude:weekly',percent:12.5,countdown:''}}}),
  snapshot({config:{language},context:{available:true,percent:66,usedText:'1k',limitText:'2k',cacheHitPct:0},quota:{available:true,stale:true,selected:{id:'other',percent:25,countdown:'1d'}}}),
  snapshot({config:{language},context:{available:false},quota:{available:true,selected:null}})
]);
for(const snap of metricSnaps)for(const cols of [1,12,30,44,45,46,54,60,120])metrics.push({snap,cols,out:tui.formatMetrics(withT(snap),cols)});
const help=[],standby=[],tooSmall=[],footer=[];
for(const language of languages){
  const translate=(/** @type {string} */key)=>i18n.t(language,key);
  for(const rows of [1,2,10,16,19,20,21,30])for(const cols of [4,24,46,80])help.push({language,cols,rows,out:tui.formatHelpLines(cols,rows,translate)});
  // The next three blocks are inline in the render function of src/tui.mjs.
  for(const rows of [0,1,2,5,12])for(const cols of [4,20,60])for(const running of [true,false]){
    const title=translate(running?'tui.standby.hidden':'tui.standby.title'),hint=translate('tui.standby.hint');
    const center=Math.max(0,Math.floor((rows-2)/2));
    standby.push({language,cols,rows,running,out:Array.from({length:rows},(_,i)=>{
      const line=text.truncateDisplay(i===center?title:i===center+1?hint:'',cols);
      return `${' '.repeat(Math.max(0,Math.floor((cols-text.displayWidth(line))/2)))}${line}`;
    })});
  }
  for(const rows of [1,2,5])for(const cols of [2,30])
    tooSmall.push({language,cols,rows,out:Array.from({length:rows},(_,i)=>i===Math.floor(rows/2)?`\x1b[2m${text.truncateDisplay(translate('tui.tooSmall'),cols)}\x1b[0m`:'')});
  for(const cols of [10,53,54,100])for(const nameEdit of [null,{active:false,draft:'x'},{active:true,draft:'민지'}])for(const showBubble of [true,false])
    for(const pickerState of [null,{active:false,mode:'normal'},{active:true,mode:'normal'},{active:true,mode:'insert'}]){
      let plain=translate(cols>=54?'tui.hint.wide':'tui.hint.narrow');
      if(pickerState?.active&&!nameEdit?.active)plain=translate(`tui.picker.${pickerState.mode==='insert'?'hintInsert':'hintNormal'}.${cols>=54?'wide':'narrow'}`);
      const out=nameEdit?.active&&!showBubble?`\x1b[38;5;141m${text.truncateDisplay(`> ${nameEdit.draft}▏ (Enter/Esc)`,cols)}\x1b[0m`:`\x1b[2m${text.truncateDisplay(plain,cols)}\x1b[0m`;
      footer.push({language,cols,nameEdit,showBubble,picker:pickerState,out});
    }
}
const actions=[{id:'idle',label:'Idle'},{id:'petting',label:'Petting',oneShot:true},{id:'coding',label:'Coding'}];
const items=picker.buildPosePickerItems(actions,'en',(/** @type {string} */k)=>i18n.t('en',k),0);
const mouse=[];
const buttons=['left','middle','right','wheel_up','wheel_down'],kinds=['press','release','drag','wheel'];
for(let n=0;n<2500;n++){
  const snap=pick(headerSnaps),layout=tui.computeLayout(pick([20,40,80]),pick([6,10,14,24,40]));
  const state=picker.createPosePickerState();
  const open=rand(4)===0;
  if(open)picker.openPosePicker(state,items);
  const button=pick(buttons),event={type:'mouse',button,kind:button.startsWith('wheel')?'wheel':pick(kinds.slice(0,3)),
    col:1+rand(layout.cols),row:pick([1,1,2,5,6,layout.spriteStartRow+rand(layout.spriteRows+1),layout.spriteStartRow+layout.spriteRows+1,1+rand(layout.rows+2)]),shift:false,alt:false,ctrl:false};
  const flags={showHelp:rand(12)===0,nameEditActive:rand(12)===0,mouseEnabled:rand(4)!==0};
  mouse.push({snap,cols:layout.cols,rows:layout.rows,open,event,flags,
    out:tui.resolveMouseAction({mouseEvent:event,layout,snap,posePickerState:state,posePickerItems:items,...flags})});
}
// Snapshots repeat across cases, so they are stored once.
/** @type {string[]} */
const snaps=[];
for(const list of /** @type {any[][]} */([bubbles,headers,metrics,mouse]))for(const row of list){
  const key=JSON.stringify(row.snap);
  if(!snaps.includes(key))snaps.push(key);
  row.snap=snaps.indexOf(key);
}
const chromeVectors={snaps:snaps.map(k=>JSON.parse(k)),layouts:layoutVectors,colors,xterm,bubbles,headers,metrics,help,standby,tooSmall,footer,mouse,pickerActions:actions};

const dest=join(root,'crates/gc-tui/tests/vectors');
const files={kitty:{sizes,scripts:kittyScripts,lookahead},halfblock:halfVectors,chrome:chromeVectors};
const check=process.argv.includes('--check');
if(!check)mkdirSync(dest,{recursive:true});
for(const [name,value] of Object.entries(files)){
  const output=JSON.stringify(value)+'\n',path=join(dest,`${name}.json`);
  if(check){if(readFileSync(path,'utf8')!==output)throw new Error(`${name} vectors differ`);}else writeFileSync(path,output);
}
console.log(check?'P4 WP-D vectors OK':'wrote P4 WP-D vectors');
