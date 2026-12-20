import {importInternal, pluginPath} from './plugin-path.mjs';
// Probe upstream context host customization counts and model selection.
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=pluginPath();
let customizationCounts,summarize;
({customizationCounts,summarize}=await importInternal(plugin,['customizationCounts','summarize']));
const {home,appData,models}=JSON.parse(process.argv[2]);
const counts=customizationCounts(appData,home);
const results=models.map((/** @type {{database:string,selected:string,steps:unknown[]}} */ item)=>summarize(item.steps,{database:{model:item.database},selected:item.selected}).model);
process.stdout.write(JSON.stringify({counts,models:results}));
