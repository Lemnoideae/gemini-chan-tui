import {pluginPath} from './plugin-path.mjs';
// Context data directory discovery from the pinned upstream snapshot.
import {join} from 'node:path';
import {pathToFileURL} from 'node:url';
const plugin=pluginPath();
const {findHostAppDataDir,findAppDataDirs}=await import(pathToFileURL(join(plugin,'scripts/context-engine.mjs')).href);
const {dataDir,home}=JSON.parse(process.argv[2]);
process.stdout.write(JSON.stringify({host:findHostAppDataDir(dataDir)??null,dirs:findAppDataDirs({dataDir,home})}));
