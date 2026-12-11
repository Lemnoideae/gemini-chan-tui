// Explicit-offset ISO date parser vectors; legacy formats are intentionally not yet covered.
import {join,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {readFileSync,writeFileSync} from 'node:fs';
const root=join(dirname(fileURLToPath(import.meta.url)),'../../..');
const strings=['0000','1970','2024','2024-02','+010000','-000001','+010000-02','2024-02T00:00Z','2024-01-01t12:00z','2024-01-01 12:00:00Z','2024-01-01T12:00+0900','2024-01-01T00:00-0500','2024-01-01T00:00+09','1970-01-01','1970-01-01T00:00Z','1970-01-01T00:00:00Z','1970-01-01T00:00:00.000Z','2024-02-29T12:34:56.123456+09:00','2024-02-31T24:00:00.000Z','2024-01-01T00:00:00-05:00','2024-01-01T00:00:00.1Z','2024-01-01T00:00:00.01Z','2024-01-01T00:00:00.001Z','+010000-01-01T00:00:00.000Z','-000001-01-01T00:00:00.000Z','+275760-09-13T00:00:00.000Z','-271821-04-20T00:00:00.000Z','-000000-01-01T00:00:00Z','2024-13-01','2024-00-01','2024-01-32','2024-01-01T24:00:01Z','2024-01-01T12:60Z','2024-01-01T00:00:00+24:00','invalid'];
const rows=strings.map(input=>{const value=Date.parse(input);return {input,output:Number.isFinite(value)?value:null};});
const localStrings=['2024-03-10T01:59:59','2024-03-10T02:30:00','2024-03-10T03:00:00','2024-11-03T01:30:00','2024-11-03T02:00:00','2024-02-31T24:00','2024-07-01T12:00:00','2024-07-01t12:00:00','2024-07-01 12:00:00','+010000-01-01T12:00:00','+100000-06-01T12:00:00','-010000-01-01T12:00:00','+275760-09-13T00:00:00','+275760-09-13T04:00:00','-271821-04-20T00:00:00','2024-07-01','2024-07-01T12:00:00Z'];
for(const year of [-200000,-10000,-9999,9999,10000,12345,100000,200000,275000]) for(const month of ['01','03','07','11']) for(const day of ['01','15']) {
 const prefix=(year<0?'-':'+')+String(Math.abs(year)).padStart(6,'0');
 localStrings.push(`${prefix}-${month}-${day}T02:30:00`);
}
const local=[];
for(const zone of ['UTC','America/New_York','Asia/Seoul','Pacific/Apia']){process.env.TZ=zone;for(const input of localStrings){const value=Date.parse(input);local.push({zone,input,output:Number.isFinite(value)?value:null});}}
const slash=[];
const slashStrings=['1/2/2024','2024/1/2','01/02/03','50/01/01','0000/01/01','1/1/0001','2024/02/31','2024/13/01','1/2','31/1/1','32/1/1','49/1/1','13/1/1','1/2/999','1/2/10000','123/1/1','1/2/0','1/2/49','0/1','2024/1','1/1/1234567','1/2/3/4','1/0/1','  12/31/2024  ','1/2/2024 1:2','1/2/2024 1:02','1/2/2024 24:00','1/2/2024 12:00Z','1/2/2024 12:00 UTC','1/2/2024 12:00 EST','1/2/2024 12:00:00.123456','1/2/2024Z','1/2/2024T12:00:00Z','1/2/2024 12:3:4Z','1/2/2024 GMT','1/2/2024 PDT','1/2/2024 12:00:00.0000','1/2/2024 23:60','1/2/2024 25:00',...['+0','+9','+24','+99','+090','+2400','+2360','+9:00','+09:0','+09:00','+00000','GMT+9','UTC+0900','EST+0900','+1:99','+9999','-0530'].map(z=>'1/2/2024 12:00 '+z),'1/2/2024 12:00+09:00','1/2/2024 GMT+0900','1/2/2024 12:00 +999999999999999999999999:00','1/2/2024 12:00 +9999999999999999:00',...[5,6,7,8,9,10].map(n=>'1/2/2024 12:00 +'+'9'.repeat(n)+':00')];
for(const zone of ['UTC','America/New_York','Asia/Seoul','Pacific/Apia']) {process.env.TZ=zone; for(const input of slashStrings){const value=Date.parse(input);slash.push({zone,input,output:Number.isFinite(value)?value:null});}}
const dest=join(root,'crates/gc-engine/tests/vectors/date-parse.json'),output=JSON.stringify({rows,local,slash},null,2)+'\n';
if(process.argv.includes('--check')){if(readFileSync(dest,'utf8')!==output)throw new Error('date parse vectors differ');console.log('date parse vectors OK');}else{writeFileSync(dest,output);console.log('wrote date parse vectors');}
