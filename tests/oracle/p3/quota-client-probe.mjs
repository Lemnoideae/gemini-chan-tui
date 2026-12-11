import {pluginPath} from './plugin-path.mjs';
// Run pinned Node quota client against the same executable fixture as Rust.
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=pluginPath();
const {fetchAgyQuota}=await import(pathToFileURL(join(plugin,'sidecars/gemini_chan/quota-client.mjs')).href);
const {executable,env,home,timeoutMs}=JSON.parse(process.argv[2]);
process.stdout.write(JSON.stringify(await fetchAgyQuota({executable,env,home,timeoutMs,platform:'linux'})));
