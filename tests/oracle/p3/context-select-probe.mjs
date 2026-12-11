// Probe upstream context selection against a shared filesystem fixture.
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {createContextEngine}=await import(pathToFileURL(join(plugin,'scripts/context-engine.mjs')).href);
const {directory,home,appData,id,hasId}=JSON.parse(process.argv[2]);
delete process.env.ANTIGRAVITY_EXECUTABLE_DATA_DIR;
const engine=createContextEngine({directory:directory??undefined,home,clock:()=>0});
const target=engine.select(hasId?id:undefined,appData??undefined);
process.stdout.write(JSON.stringify({conversation:target.id??null,unspecified:target.id===undefined,brain:target.brain??null,appData:target.appDataDir??null}));
