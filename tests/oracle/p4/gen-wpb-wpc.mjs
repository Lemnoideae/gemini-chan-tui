// Node differential vectors for the P4 pure TUI modules and the input decoder.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
process.env.TZ='UTC';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
/** @param {string} name @returns {Promise<any>} */
const load=name=>import(pathToFileURL(join(root,'src',name)).href);
const text=await load('text.mjs'),geo=await load('sprite-geometry.mjs'),sel=await load('selection.mjs'),
  picker=await load('pose-picker.mjs'),input=await load('input.mjs'),i18n=await load('i18n-ko.mjs');

let seed=0x5eed;
/** @param {number} n */
const rand=n=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return (seed>>>8)%n;};
/** @template T @param {T[]} list @returns {T} */
const pick=list=>list[rand(list.length)];
/** @param {string[]} list @param {number} max */
const mix=(list,max)=>Array.from({length:rand(max+1)},()=>pick(list)).join('');

// text
const pieces=['a','B','7','#','*',' ','  ','\t','\n',' ','　','﻿','\u0085','.','…','한','글','ㄱ','각','漢','字','かな','é','é','́',
  '😀','👨‍👩‍👧','🇰🇷','🇰','1️⃣','#⃣','❤','❤️','☝🏽','⌚','✦','✓','▸','│','─','‍','️','\u0007','\u007f','क्षि','\r\n',
  '\x1b[31m','\x1b[0m','\x1b[?25l','\x1b[1;2 q','\x1b_Gi=1;OK\x1b\\','\x1b]8;;http://x\x07','\x1b]0;t\x1b\\','\x1b','\x1b[','\x1b_','\x1b]','\x1b\\','supercalifragilistic','word'];
const samples=['','hello','hello world','  many   spaces  here  ','한글 테스트 문장입니다','공백없이길게이어지는한국어문장은글자단위로나뉩니다','a\x1b[31mred\x1b[0m z',
  '👨‍👩‍👧👨‍👩‍👧 family','ab 漢字漢字漢字','x supercalifragilisticexpialidocious y',...pieces,...Array.from({length:250},()=>mix(pieces,14))];
const textVectors={
  strings:samples.map((i,n)=>({i,strip:text.stripAnsi(i),graphemes:text.splitGraphemes(i),width:text.displayWidth(i),graphemeWidth:text.graphemeWidth(i),
    truncate:[0,1,2,3,text.displayWidth(i),text.displayWidth(i)+1,n%23].map(w=>[w,text.truncateDisplay(i,w)]),
    pad:[0,n%31].map(w=>[w,text.padRight(i,w)]),
    wrap:[[0,1],[4,1],[4,3],[5,2],[n%19,1+n%3],[12,3],[80,3]].map(([w,l])=>[w,l,text.wrapText(i,w,l)])})),
  chars:[0,9,31,32,65,126,127,159,160,0x300,0x36f,0x370,0x1100,0x115f,0x1160,0x1ab0,0x200d,0x20d0,0x2329,0x231a,0x2600,0x2614,0x2764,0x2e80,0x303e,0x303f,0x3040,0x3248,0x324f,0x4dc0,0x4e00,0xa4cf,0xa4d0,0xa960,0xac00,0xd7a3,0xf900,0xfe0e,0xfe0f,0xfe10,0xfe30,0xff01,0xff61,0xffe0,0x1f004,0x1f1e6,0x1f300,0x1f600,0x1f9d1,0x1faff,0x1fb00,0x20000,0x3fffd,0x3fffe]
    .map(c=>[c,text.charWidth(String.fromCodePoint(c))])
};

// sprite geometry
const scales=['auto','1x','2x','3x','4x','5x','6x','1','6',' 2X ','﻿3﻿','AUTO','7','0','','x','1xx','01'];
/** @type {any[]} */
const placements=[];
/** @param {any} request */
const place=request=>placements.push({request,out:geo.computeSpritePlacement(request)});
for(const scale of geo.SCALE_MODES)for(const align of ['center','right'])for(const clipRightRatio of [0,0.45])
  for(const anchor of [null,{row:3,col:20},{row:-7.5,col:-1.5},{row:2.5,col:200},{row:100,col:4}])
    place({row:2,col:3,availCols:41,availRows:15,srcWidth:192,srcHeight:208,clipRightRatio,align,scale,anchor});
for(let n=0;n<600;n++)place({row:rand(10),col:1+rand(10),availCols:1+rand(120),availRows:1+rand(50),srcWidth:1+rand(600),srcHeight:1+rand(600),
  clipRightRatio:pick([0,0.1,0.45,0.5,0.999]),align:pick(['center','right']),scale:pick(geo.SCALE_MODES),
  anchor:rand(2)?{row:(rand(200)-100)/2,col:(rand(300)-150)/2}:null});
const geometryVectors={scales:scales.map(i=>[i,geo.normalizeScale(i)]),placements};

// selection
const normalize=[];
for(const a of [-3,0,1,5,9])for(const b of [-1,0,1,4])for(const c of [0,1,5,7])for(const d of [0,1,4])normalize.push([[a,b,c,d],sel.normalizeSelection(a,b,c,d)]);
const rowTexts=['hello world  \t','한글 텍스트 漢字','a😀b👨‍👩‍👧c 🇰🇷','é́ ‍x','',' \t ','trail   '];
const extract=[];
for(let n=0;n<300;n++){
  const rows=Array.from({length:rand(5)},()=>[1+rand(9),pick(rowTexts)]);
  const range={startCol:rand(20),startRow:rand(10),endCol:rand(20),endRow:rand(10)};
  extract.push({rows,range,out:sel.extractSelectedText(new Map(/** @type {any} */(rows)),range)});
}
const highlight=[];
for(const t of rowTexts)for(const [a,b] of [[1,1],[2,2],[3,7],[7,3],[0,4],[9,40],[50,60]])highlight.push([t,a,b,sel.highlightRowLine(t,a,b)]);
const osc52=[];
for(const t of ['','abc','한글😀é','ab\n한','x'.repeat(20)])for(const max of [0,1,2,3,4,5,8,8192])osc52.push([t,max,sel.buildOsc52Sequence(t,max)]);
osc52.push(['가'.repeat(3000),8192,sel.buildOsc52Sequence('가'.repeat(3000))]);
const selectionVectors={normalize,extract,highlight,osc52};

// pose picker
const actions=[{id:'idle',label:'Idle',icon:'·'},{id:'sleeping',label:'Sleeping',icon:'z'},{id:'coding',label:'Coding',icon:''},
  {id:'petting',label:'Petting',oneShot:true,icon:'♡'},{id:'reset_hype',label:'Reset Hype',oneShot:true},{id:'custom_pose',label:'custom_pose'},
  {id:'unlabelled'},{id:'very_long_identifier_for_truncation',label:'아주 긴 이름을 가진 포즈 동작 라벨입니다 정말로 깁니다',oneShot:true}];
const languages=['ko','en','ja','zh','zh-TW'];
const keys=['title','autoItem','searchPlaceholder','empty','once','loop','hintNormal.wide','hintNormal.narrow','hintInsert.wide','hintInsert.narrow'].map(k=>`tui.picker.${k}`);
/** @param {string} language */
const translator=language=>/** @param {string} key */key=>i18n.t(language,key);
const noon=Date.UTC(2026,0,1,12),night=Date.UTC(2026,0,1,23);
const builds=languages.flatMap(language=>[noon,night].map(now=>({language,now,items:picker.buildPosePickerItems(actions,language,translator(language),now),
  translations:Object.fromEntries(keys.map(k=>[k,i18n.t(language,k)]))})));
const queries=['','  ','CO','coding','낮잠','꾸벅','꾸','auto','자동','自動','自动','au','pet','_','zzz','잠','  Idle  ','()','e'];
const filters=builds.flatMap((build,b)=>queries.map(q=>[b,q,picker.filterPosePickerItems(build.items,q).map((/** @type {any} */i)=>i.id)]));
const dirs=['up','down','left','right'];
const randomEvent=()=>pick([
  ()=>({type:'escape'}),()=>({type:'confirm'}),()=>({type:'quit'}),()=>({type:'select_index',index:rand(14)-3,confirm:rand(4)===0}),
  ()=>({type:'move',dir:pick(dirs)}),()=>({type:'move',dir:pick(dirs)}),()=>({type:'cursor',dir:pick(['left','right'])}),
  ()=>({type:'page',dir:pick(['up','down'])}),()=>({type:'jump',target:pick(['top','bottom'])}),
  ()=>({type:'enter_insert',position:pick(['before','after','start','end'])}),()=>({type:'toggle_oneshot_mode'}),
  ()=>({type:'clear_query'}),()=>({type:'backspace'}),()=>({type:'delete'}),
  ()=>({type:'insert',text:pick(['a','o','d','잠','꾸벅','é','́','😀','pet','in','x y'])}),()=>({type:'insert',text:pick(['p','t','자'])})])();
const scripts=[],hits=[],formats=[];
for(let n=0;n<90;n++){
  const b=rand(builds.length),{items,language}=builds[b];
  const options={pinnedId:pick([null,'petting','coding','missing','sleeping','']),autoMode:rand(2)===0};
  const state=picker.createPosePickerState();
  picker.openPosePicker(state,items,options);
  const opened={...state},steps=[],visibleRows=pick([1,2,3,5,7]);
  for(let s=0;s<14;s++){
    const event=randomEvent(),outcome=picker.applyPosePickerEvent(state,event,items,visibleRows);
    steps.push({event,outcome,state:{...state}});
    const cols=pick([0,3,4,6,30,53,54,80]),rows=pick([0,1,2,3,4,5,7,8,12]);
    if(s%2===0){
      const format={cols,rows,activePinnedId:options.pinnedId,autoMode:options.autoMode};
      formats.push({b,state:{...state},options:format,out:picker.formatPosePickerLines(state,items,{...format,translate:translator(language)})});
    }
    const pointer={cols,rows,spriteStartRow:3,col:rand(cols+4)-1,row:2+rand(rows+3)};
    const hit=picker.hitTestPosePicker(state,items,pointer);
    hits.push({b,state:{...state},pointer,out:hit});
  }
  if(n%20===0){picker.closePosePicker(state);steps.push({close:true,state:{...state}});}
  scripts.push({b,options,opened,visibleRows,steps});
}
for(const rows of [2,3,5,8,12])for(const cols of [3,30,54,80])for(const mode of ['once','loop'])for(const autoMode of [true,false]){
  const {items,language}=builds[0],state=picker.createPosePickerState();
  picker.openPosePicker(state,items,{pinnedId:'petting',autoMode});state.oneShotMode=/** @type {any} */(mode);
  const options={cols,rows,activePinnedId:'petting',autoMode};
  formats.push({b:0,state:{...state},options,out:picker.formatPosePickerLines(state,items,{...options,translate:translator(language)})});
}
const listRows=Array.from({length:16},(_,rows)=>picker.getPickerListRows(rows));
const pickerVectors={actions,builds,filters,scripts,hits,formats,listRows};

// input
const singles=['h','H','p','P',' ','t','T','f','F','m','M',']','[','a','A','n','N','o','O','l','L','s','S','x','X','0','1','2','3','4','5','6','b','B','u','U','g','G','w','W','e','E','?','q','Q','\x03','r','R','z','7'];
const fragments=[...singles,'\x1ba','\x1bA','\x1b[97;3u','\x1b[65;3u','\x1b[97;3;97u','\x1b[65;3;65u','\x1b[97;11u','\x1b[65;11u','\x1b[97;5u',
  '\x1b_Gi=7,p=1;OK\x1b\\','\x1b_Gi=12,p=1;ENOENT:missing\x1b\\','\x1b_Gp=1,i=3;ENOMEM\x07','\x1b_Gq=2;EINVAL: a;b\x1b\\','\x1b_Gi=1x;bad\x07','\x1b_Gi=4;\x07','\x1b_Gno-semicolon\x1b\\','\x1b_other\x07',
  '\x1b]52;c;aGk=\x07','\x1b]11;rgb:0/0/0\x1b\\','\x1b[?1;2c','\x1b[200~','\x1b[201~','\x1bOP','\x1bO','\x1b[','\x1b]','\x1b_','\x1b','\x1b\x1b','\x1bz','\x1b한',
  ...[0,1,2,3,4,8,16,28,32,33,34,35,64,65,66,96,128].flatMap(c=>[`\x1b[<${c};10;5M`,`\x1b[<${c};3;40m`]),'\x1b[<0;1','\x1b[<;1;1M',
  '\x1b[A','\x1b[B','\x1b[C','\x1b[D','\x1bOA','\x1bOD','\x1b[1;5C','\x1b[1;2:1A','\x1b[H','\x1b[F','\x1bOH','\x1bOF','\x1b[1~','\x1b[4~','\x1b[3~','\x1b[5~','\x1b[6~','\x1b[2~',
  '\x1b[27u','\x1b[13;2u','\x1b[127u','\x1b[9;1:3u','\x1b[1277u','\x1b[27;u','\r','\n','\r\n','\t','\x15','\x7f','\x08','\x01','/','i','I','j','k','G',
  '한','글','é','😀','hello','낮잠'];
const bytes=/** @param {string} s */s=>[...Buffer.from(s,'utf8')];
const invalid=[[0xff],[0x80],[0xc3],[0xe2,0x82],[0xf0,0x9f,0x98],[0xc0,0xaf],[0xed,0xa0,0x80],[0xf4,0x90,0x80,0x80]];
/** @param {string} mode @param {number[][]} chunks */
function stream(mode,chunks){
  const parser=input.createTerminalInputParser();
  return {mode,chunks,out:chunks.map(chunk=>{
    const buffer=Buffer.from(chunk);
    const batch=mode==='key'?parser.feed(buffer):mode==='text'?parser.feedText(buffer):parser.feedPicker(buffer,/** @type {any} */(mode));
    return {...batch,pending:parser.pendingLength};
  })};
}
const modes=['key','text','normal','insert'],streams=[],oneShots=[];
for(const mode of modes){
  for(const f of fragments)streams.push(stream(mode,[bytes(f)]));
  const composite=bytes('p한😀\x1b[<0;10;5M\x1b_Gi=12;ENOENT\x1b\\\x1b]0;x\x07\x1bOA\x1b[97;3uq\x1b[13u\x1ba\r\n');
  for(let at=0;at<=composite.length;at++)streams.push(stream(mode,[composite.slice(0,at),composite.slice(at)]));
  streams.push(stream(mode,composite.map(b=>[b])));
  for(const [head,size] of [['\x1b_',4093],['\x1b_',4094],['\x1b]',5000],['\x1b[',253],['\x1b[',254]])
    streams.push(stream(mode,[bytes(head+'1'.repeat(Number(size))),bytes('p')]));
  streams.push(stream(mode,[bytes('\x1b_'+'한'.repeat(3000)),bytes('\x07p')]));
}
for(let n=0;n<700;n++){
  const all=Array.from({length:1+rand(7)},()=>rand(12)===0?pick(invalid):bytes(pick(fragments))).flat();
  const chunks=[];
  for(let at=0;at<all.length;){const size=1+rand(rand(3)===0?3:12);chunks.push(all.slice(at,at+size));at+=size;}
  // Node delays replacement characters for some split invalid sequences; compare those whole.
  const split=all.some(b=>b===0xed||b===0xf4||b===0xc0)?[all]:chunks;
  streams.push(stream(pick(modes),split));
}
for(const f of [...fragments,'hH','abc\x1b[','\x1b_Gi=1;E\x07x']){
  const raw=bytes(f),chunk=Buffer.from(raw);
  oneShots.push({bytes:raw,terminal:input.parseTerminalInput(chunk),keys:input.parseKeyInput(chunk),normal:input.parsePickerInput(chunk),insert:input.parsePickerInput(chunk,'insert')});
}
const inputVectors={streams,oneShots};

const dest=join(root,'crates/gc-tui/tests/vectors');
const files={'text':textVectors,'sprite-geometry':geometryVectors,'selection':selectionVectors,'pose-picker':pickerVectors,'input':inputVectors};
const check=process.argv.includes('--check');
if(!check)mkdirSync(dest,{recursive:true});
for(const [name,value] of Object.entries(files)){
  const output=JSON.stringify(value)+'\n',path=join(dest,`${name}.json`);
  if(check){if(readFileSync(path,'utf8')!==output)throw new Error(`${name} vectors differ`);}else writeFileSync(path,output);
}
console.log(check?'P4 WP-B/C vectors OK':'wrote P4 WP-B/C vectors');
