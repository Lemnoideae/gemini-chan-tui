// Node vectors for the Korean quote book and multilingual merge.
import {dirname,join} from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;
if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR must point to the pinned plugin');
const local=await import(pathToFileURL(join(root,'src/i18n-ko.mjs')).href);
const upstream=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quotes.mjs')).href);
const ko=JSON.parse(readFileSync(join(root,'src/quotes-ko.json'),'utf8'));
const ids=['idle','coding','coffee','missing'];
const builtin={states:{idle:['hello','shared'],coding:['code']},ambient:['idle']};
const localized={ko,zh:{states:{idle:['你好']}},ja:{states:{idle:['こんにちは']}},'zh-TW':{states:{idle:['您好']}}};
const customs=[null,{states:{idle:[' extra ','shared']},languages:{ko:{states:{idle:[' 안녕 ','',ko.states.idle[0]]},ambient:['주문']},ja:{states:{idle:['追加']}}}}];
const rows=customs.map(custom=>({ids,builtin,localized,custom,result:local.mergeQuotesWithKo(ids,builtin,localized,custom,upstream.mergeQuotes,upstream.mergeLocalizedQuotes)}));
const output=JSON.stringify({ko,rows},null,2)+'\n',dest=join(root,'crates/gc-engine/tests/vectors/l10n-quotes.json');
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('l10n quote vectors differ');console.log('l10n quote vectors OK');}else{writeFileSync(dest,output);console.log('wrote l10n quote vectors');}
