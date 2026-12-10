// Explicit-offset ISO date parser vectors; legacy formats are intentionally not yet covered.
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const strings=['1970-01-01','1970-01-01T00:00Z','1970-01-01T00:00:00Z','1970-01-01T00:00:00.000Z','2024-02-29T12:34:56.123456+09:00','2024-02-31T24:00:00.000Z','2024-01-01T00:00:00-05:00','2024-01-01T00:00:00.1Z','2024-01-01T00:00:00.01Z','2024-01-01T00:00:00.001Z','+010000-01-01T00:00:00.000Z','-000001-01-01T00:00:00.000Z','+275760-09-13T00:00:00.000Z','-271821-04-20T00:00:00.000Z','-000000-01-01T00:00:00Z','2024-13-01','2024-00-01','2024-01-32','2024-01-01T24:00:01Z','2024-01-01T12:60Z','2024-01-01T00:00:00+24:00','invalid'];
const rows=strings.map(input=>{const value=Date.parse(input);return {input,output:Number.isFinite(value)?value:null};});
const dest=join(root,'crates/gc-engine/tests/vectors/date-parse.json'),output=JSON.stringify(rows,null,2)+'\n';
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('date parse vectors differ');console.log('date parse vectors OK');}else{writeFileSync(dest,output);console.log('wrote date parse vectors');}
