// Probe the pinned quota client with a controlled environment and fake runner.
import {pathToFileURL} from 'node:url';
import {join} from 'node:path';
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {resolveAgyExecutable,fetchAgyQuota}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota-client.mjs')).href);
const {env,home,executable}=JSON.parse(process.argv[2]);
const resolved=resolveAgyExecutable({env,home,platform:'linux'}) ?? null;
let call=null;
/** @param {string} command @param {string[]} args @param {{env: Record<string,string>}} options */
async function runFile(command,args,options){call={command,args,env:options.env};return {stdout:'{}'};}
await fetchAgyQuota({env,home,platform:'linux',executable,runFile});
process.stdout.write(JSON.stringify({resolved,call}));
