// Differential vectors for player-name dialogue; these names need no sanitization.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const m=await import(pathToFileURL(join(root,'src/player-name.mjs')).href);
const names=['','민수','철수','봄','강','Kim','Sam','lee','A1','A2','7','東京','🐈'];
const templates=['{?name:{name:아/야}, |너, }반가워!', '{?name:{name:은/는} |너는 }아침 잘 맞이했어?', '{?name:hello {?name:{name}|none}|nobody}', '{?name:yes}', '{?name:unclosed', 'before {name} after', '{name:이랑/랑} {name:foo/bar/baz}', '{name:} {name:bad}', '  {name}   hi  '];
const batchim=names.map(name=>({name,result:m.hasBatchim(name)}));
const josa=[];for(const name of names)for(const spec of ['아/야','은/는','이/가','과/와','이랑/랑','foo/bar/baz','invalid','/'])josa.push({name,spec,result:m.resolveKoreanJosa(name,spec)});
const dialogue=[];for(const name of names)for(const template of templates)dialogue.push({name,template,result:m.formatPlayerDialogue(template,name)});
const output=JSON.stringify({batchim,josa,dialogue},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/player-name.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('player name vectors differ');console.log('player name vectors OK');}else{writeFileSync(dest,output);console.log('wrote player name vectors');}
