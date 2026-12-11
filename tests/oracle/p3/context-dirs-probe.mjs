// Context data directory discovery from the pinned upstream snapshot.
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=process.env.GEMINI_CHAN_PLUGIN_DIR;if(!plugin)throw new Error('GEMINI_CHAN_PLUGIN_DIR required');
const {findHostAppDataDir,findAppDataDirs}=await import(pathToFileURL(join(plugin,'scripts/context-engine.mjs')).href);
const {dataDir,home}=JSON.parse(process.argv[2]);
process.stdout.write(JSON.stringify({host:findHostAppDataDir(dataDir)??null,dirs:findAppDataDirs({dataDir,home})}));
