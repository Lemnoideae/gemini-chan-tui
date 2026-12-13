// Generate JS Date boundary and time-zone vectors in isolated processes.
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
const repo = join(dirname(fileURLToPath(import.meta.url)), '../../..');
const dest = join(repo, 'crates/gc-engine/tests/vectors/clock.json');
const timestamps = [-8640000000000001,-8640000000000000,-62198755200000,-62167219200000,-1,0,253402300799999,253402300800000,8640000000000000,8640000000000001,'NaN'];
const localTimes = [0, 1700000000000, 1710053999999,1710054000000,1730613599999,1730613600000];
const program = `const times=${JSON.stringify(timestamps)};const local=${JSON.stringify(localTimes)};const iso=times.map(v=>{const n=v==='NaN'?NaN:v;try{return {input:v,output:new Date(n).toISOString()}}catch{return {input:v,output:null}}});const calendar=local.map(ms=>{const d=new Date(ms);return {ms,year:d.getFullYear(),month:d.getMonth()+1,day:d.getDate(),hour:d.getHours(),minute:d.getMinutes(),second:d.getSeconds(),millisecond:d.getMilliseconds(),weekday:d.getDay()}});console.log(JSON.stringify({iso,calendar}));`;
/** @type {Record<string, unknown>} */
const zones = {};
for (const tz of ['UTC','America/New_York']) {
  const child = spawnSync(process.execPath, ['-e', program], {encoding:'utf8',env:{...process.env,TZ:tz}});
  if (child.error || child.status !== 0) throw new Error(String(child.error ?? child.stderr));
  zones[tz] = JSON.parse(child.stdout);
}
const output = JSON.stringify(zones,null,2)+'\n';
if (process.argv.includes('--check')) {
  if (readFileSync(dest,'utf8') !== output) throw new Error('clock vectors differ');
  console.log('clock vectors OK');
} else { writeFileSync(dest,output); console.log('wrote clock vectors'); }
