// Node differential vectors for the local i18n layer.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const m=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
const tags=['','ko','ko-KR','en_US',' EN-us ','ja-JP','zh','zh-TW','zh-HK','zh-MO','zh-Hant-TW','zh-Hans','fr','\ufeffJA\ufeff'];
const languages=tags.map(input=>({input,output:m.normalizeLanguage(input)}));
const times=[];
for(const zone of ['UTC','America/New_York']) {
 process.env.TZ=zone;
 for(const input of ['2024-01-01T00:00:00Z','2024-01-01T00:59:00Z','2024-01-01T01:00:00Z','2024-01-01T06:00:00Z','2024-01-01T09:00:00Z','2024-01-01T12:00:00Z','2024-01-01T12:30:00Z','2024-01-01T14:00:00Z','2024-01-01T18:00:00Z','2024-01-01T21:00:00Z','2024-03-10T07:00:00Z','2024-11-03T06:00:00Z']) {
  const now=Date.parse(input);times.push({zone,now,sleep:m.getSleepVariant(now),slot:m.getIdleTimeSlot(now)});
 }
}
process.env.TZ='UTC';
const now=1700000000000, countdown=[];
for(const language of ['ko','en','ja','zh','zh-TW','fr'])for(const remaining of [-1,0,1,59999,60000,3599999,3600000,86399999,86400000,90060000]) {
 const input=new Date(now+remaining).toISOString();countdown.push({language,input,now,output:m.formatCountdown(input,now,language)});
}
for(const input of ['garbage','2024-01-01T00:00:00Z']) countdown.push({language:'ko',input,now,output:m.formatCountdown(input,now,'ko')});
const output=JSON.stringify({languages,times,countdown},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/l10n.json');
if(process.argv.includes('--check')) {if(readFileSync(dest,'utf8')!==output)throw new Error('l10n vectors differ');console.log('l10n vectors OK');} else {writeFileSync(dest,output);console.log('wrote l10n vectors');}
