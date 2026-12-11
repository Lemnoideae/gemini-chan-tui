// Generate the Node Unicode emoji properties and width examples used by player names.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const m=await import(pathToFileURL(join(root,'src/text.mjs')).href);
/** @param {RegExp} re */
function ranges(re) {
 /** @type {Array<[number,number]>} */ const out=[];let start=-1,previous=-1;
 for(let cp=0;cp<=0x10ffff;cp++) {
  if(cp>=0xd800 && cp<=0xdfff)continue;
  if(re.test(String.fromCodePoint(cp))) {if(start<0)start=cp;previous=cp;}
  else if(start>=0) {out.push([start,previous]);start=-1;}
 }
 if(start>=0)out.push([start,previous]);return out;
}
const emoji=ranges(/\p{Emoji}/u),presentation=ranges(/\p{Emoji_Presentation}/u);
const samples=['A','한','1','©','©️','☀','☀️','😀','🐱','🇰🇷','1️⃣','👩‍💻','é','가','가','\u200d','\ufe0f','\u20e3','猫'];
const widths=samples.map(input=>({input,result:m.graphemeWidth(input)}));
const chars=[];for(const [start,end] of [...emoji,...presentation])for(const cp of [start-1,start,end,end+1])if(cp>=0&&cp<=0x10ffff&&!(cp>=0xd800&&cp<=0xdfff))chars.push({cp,result:m.charWidth(String.fromCodePoint(cp))});
const files=[['name-width-properties.json',{emoji,presentation}],['name-width-vectors.json',{widths,chars}]];
for(const [name,value] of files) {const dest=join(root,'crates/gc-engine/tests/vectors',/** @type {string} */ (name)),output=JSON.stringify(value)+'\n';if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error(`${name} differs`);}else writeFileSync(dest,output);}
console.log('name width vectors '+(process.argv.includes('--check')?'OK':'written'));
