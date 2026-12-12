// Node vectors for the supported ECMAScript Date Time String Format.
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const inputs=[
 '0000','1970','2024','2024-02','2024-02-29','2024-02-31',
 '+010000','-000001','+010000-02','+275760-09-13','-271821-04-20',
 '2024T12:34','2024-02T12:34','2024-02-29T12:34',
 '2024-02-29T12:34:56','2024-02-29T12:34:56.123',
 '2024-02-29T12:34Z','2024-02-29T12:34:56Z','2024-02-29T12:34:56.123Z',
 '2026-12-15T11:43:07Z','2024-01-01T00:00+09:00','2024-01-01T00:00-05:30',
 '2024-02-29T24:00','2024-02-29T24:00:00.000Z','2024-02-29T24:00:00.001Z',
 '+275760-09-13T00:00:00.000Z','+275760-09-13T00:00:00.001Z',
 '-271821-04-20T00:00:00.000Z','-271821-04-19T23:59:59.999Z',
 '2024-00','2024-13','2024-01-00','2024-01-32','2024-01-01T25:00',
 '2024-01-01T12:60','2024-01-01T12:00:60','2024-01-01T12:00+24:00',
 '2024-01-01T12:00+01:60','2024-03-10T01:59:59','2024-03-10T02:30:00',
 '2024-03-10T03:00:00','2024-11-03T01:30:00','2024-11-03T02:00:00',
];
const rows=[];
for(const zone of ['UTC','America/New_York']) {
 process.env.TZ=zone;
 for(const input of inputs) {const value=Date.parse(input);rows.push({zone,input,output:Number.isFinite(value)?value:null});}
}
// Intentional non-spec differences: Node may parse these, but Rust returns NaN.
const unsupported=['-000000','2024-1-1','Dec 15 2026','2026-12-15 11:43:07Z','2024-01-01t12:00z','2024-01-01T12:00+0900','2024-01-01T00:00:00.1Z','2024-01-01T00:00:00.1234Z','2024-01-01T00:00:00.Z','2024-01-01Z',' 2024-01-01 ',''];
const output=JSON.stringify({rows,unsupported},null,2)+'\n';
const dest=join(root,'crates/gc-engine/tests/vectors/date-parse.json');
if(process.argv.includes('--check')) {if(readFileSync(dest,'utf8')!==output)throw new Error('date parse vectors differ');console.log('date parse vectors OK');}
else {writeFileSync(dest,output);console.log('wrote date parse vectors');}
