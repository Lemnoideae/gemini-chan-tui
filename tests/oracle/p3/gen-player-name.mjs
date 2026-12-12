// Differential vectors for player-name dialogue; these names need no sanitization.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const m=await import(pathToFileURL(join(root,'src/player-name.mjs')).href);
const text=await import(pathToFileURL(join(root,'src/text.mjs')).href);
const names=['','민수','철수','봄','강','Kim','Sam','lee','A1','A2','7','東京','🐈'];
const templates=['{?name:{name:아/야}, |너, }반가워!', '{?name:{name:은/는} |너는 }아침 잘 맞이했어?', '{?name:hello {?name:{name}|none}|nobody}', '{?name:yes}', '{?name:unclosed', 'before {name} after', '{name:이랑/랑} {name:foo/bar/baz}', '{name:} {name:bad}', '  {name}   hi  '];
const batchim=names.map(name=>({name,result:m.hasBatchim(name)}));
const josa=[];for(const name of names)for(const spec of ['아/야','은/는','이/가','과/와','이랑/랑','foo/bar/baz','invalid','/'])josa.push({name,spec,result:m.resolveKoreanJosa(name,spec)});
const dialogue=[];for(const name of names)for(const template of templates)dialogue.push({name,template,result:m.formatPlayerDialogue(template,name)});
const rawNames=['  A  B  ','\tA\nB\u0085 C','\ufeffA\u2003B\u3000','A\x1b[31mred\x1b[0m B','A\x1b]0;caption\x07B','A\x1b]8;;https://x\x1b\\link\x1b]8;;\x1b\\B','A\x1b_hidden 猫\x1b\\B','A\x1b]unterminated','A\x1b[?25lB','A\x1b[?broken😀'];
const normalized=[];for(const input of rawNames)for(const trim of [true,false]) {
 const plain=text.stripAnsi(input).replace(/[\x00-\x1f\x7f-\x9f]/g,'').replace(/\s+/g,' ');
 normalized.push({input,trim,result:trim?plain.trim():plain.replace(/^\s+/,'')});
}
const samples=['','hello','e\u0301e\u0301','한글','🇰🇷🇺🇸🇯🇵','👩🏽‍💻👨‍👩‍👧‍👦','猫東京','1234567890123456x','123456789012345猫','12345678901234👩🏽‍💻x','123456789012345e\u0301z','  \x1b[31m철수\x1b[0m  ','\u0000A\u0007B\ufeff C ','#️⃣ 1️⃣','🏳️‍🌈🌈','क्षि','क्‍ष','각ᆨ','a\u0301\u0327','👍🏽👩🏻‍🚀'];
const segmentation=samples.map(input=>({input,clusters:text.splitGraphemes(input),width:text.splitGraphemes(input).reduce(/** @param {number} sum @param {string} cluster */ (sum,cluster)=>sum+text.graphemeWidth(cluster),0)}));
const sanitization=[];for(const input of [...samples,...rawNames])for(const trim of [true,false])sanitization.push({input,trim,result:m.sanitizePlayerName(input,{trim})});
const formatted=samples.map(input=>({input,result:m.formatPlayerDialogue('{?name:{name:은/는} |너는 }반가워',input)}));
const output=JSON.stringify({batchim,josa,dialogue,normalized,segmentation,sanitization,formatted},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/player-name.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('player name vectors differ');console.log('player name vectors OK');}else{writeFileSync(dest,output);console.log('wrote player name vectors');}
