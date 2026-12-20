import {pluginPath} from './plugin-path.mjs';
// Probe the pinned quota client with a controlled environment and fake runner.
import {pathToFileURL} from 'node:url';
import {join} from 'node:path';
const plugin=pluginPath();
const {resolveAgyExecutable,fetchAgyQuota}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota-client.mjs')).href);
const {env,home,executable}=JSON.parse(process.argv[2]);
const resolved=resolveAgyExecutable({env,home,platform:'linux'}) ?? null;
let call=null;
/** @param {string} command @param {string[]} args @param {{env: Record<string,string>}} options */
async function runFile(command,args,options){call={command,args,env:options.env};return {stdout:'{}'};}
await fetchAgyQuota({env,home,platform:'linux',executable,runFile});
// Disabling the CLI auto update is a Windows fix that is not ported.
if(call)delete call.env.AGY_CLI_DISABLE_AUTO_UPDATE;
process.stdout.write(JSON.stringify({resolved,call}));
