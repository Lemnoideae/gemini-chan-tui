import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir, homedir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '../../..');
const plugin = process.env.GEMINI_CHAN_PLUGIN_DIR || join(homedir(), '.gemini/config/plugins/gemini-chan');
const spec = JSON.parse(readFileSync(join(here, 'fixture-spec.json'), 'utf8'));
/** @type {import('../../../src/types.d.ts').ActionDef[]} */
const actions = JSON.parse(readFileSync(join(here, spec.actionsFile), 'utf8'));
const actual = JSON.parse(readFileSync(join(plugin, 'sidecars/gemini_chan/actions.json'), 'utf8'));
const version = JSON.parse(readFileSync(join(plugin, 'package.json'), 'utf8')).version;
if (version !== spec.pluginVersion || JSON.stringify(actual) !== JSON.stringify(actions)) throw new Error('upstream plugin version/catalog drift');
process.env.GEMINI_CHAN_PLUGIN_DIR = plugin;
const {resolveActionFrames} = await import(pathToFileURL(join(repo, 'src/frames.mjs')).href);
const root = mkdtempSync(join(tmpdir(), 'gc-resolve-oracle-'));
const fake = join(root, 'plugin');
/** @param {string} path @param {string | Uint8Array} bytes */
function put(path, bytes) { mkdirSync(dirname(path), {recursive:true}); writeFileSync(path, bytes); }
/** @param {number} w @param {number} h */
function png(w,h) { const b = Buffer.alloc(24); Buffer.from([137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82]).copy(b); b.writeUInt32BE(w,16); b.writeUInt32BE(h,20); return b; }
/** @param {string} base @param {import('../../../src/types.d.ts').ActionDef} action @param {{manifest: object | string | null, present: string[]}} scenario */
function setupCache(base, action, scenario) {
  const dir = join(base, action.id);
  if (scenario.manifest === 'broken') put(join(dir,'.manifest.json'), '{broken');
  else if (scenario.manifest && typeof scenario.manifest === 'object') put(join(dir,'.manifest.json'), JSON.stringify({...scenario.manifest,frames:spec.cacheFrames}));
  for (const f of scenario.present) put(join(dir,f), 'frame');
}
try {
  put(join(fake,'sidecars/gemini_chan/actions.json'), JSON.stringify(actions));
  for (const name of new Set(['idle_01.png','idle_02.png', ...actions.flatMap(a => a.frames || [])])) put(join(fake,'assets/states',name), png(512,512));
  put(join(root,'skin/wide.png'),png(640,360)); put(join(root,'skin/square.png'),png(256,256));
  /** @type {{name:string, output:import('../../../src/types.d.ts').ResolvedActionFrames}[]} */
  const cases = [];
  /** @param {string} name @param {import('../../../src/types.d.ts').ActionDef | undefined} action @param {string | undefined} cache @param {import('../../../src/types.d.ts').SkinPack | undefined} skin */
  function record(name, action, cache, skin) {
    const out = resolveActionFrames(action, {pluginDir:fake,cacheDir:cache}, {skinPack:skin});
    out.paths = out.paths.map((/** @type {string} */ p) => relative(root,p));
    cases.push({name, output:out});
  }
  for (const scenario of spec.scenarios) for (const action of actions) {
    const base = join(root,'caches',scenario.name);
    setupCache(base, action, scenario);
    record(`${scenario.name}/${action.id}`,action,base,undefined);
  }
  record('none',undefined,undefined,undefined);
  const action = actions[0];
  for (const kind of spec.skinCases) {
    const base = join(root,'skins-cache',kind);
    const withBase = ['video-no-cache-base','missing-media-base','empty-override-base'].includes(kind);
    if (withBase) setupCache(base,action,spec.scenarios[0]);
    if (kind === 'video-cache') setupCache(join(base,'_skins','pack'),action,spec.scenarios[0]);
    /** @type {{video?:string, frames?:string[]}} */
    const override = {};
    if (kind.startsWith('video-')) override.video = 'video.webm';
    if (kind.endsWith('wide')) override.frames = ['wide.png'];
    if (kind === 'static-square-no-base') override.frames = ['square.png'];
    if (kind === 'static-wide-no-base') override.frames = ['wide.png'];
    if (kind === 'missing-media-base') override.frames = ['missing.png'];
    const files = new Map(['wide.png','square.png'].map(name => [name,{path:join(root,'skin',name),dev:0,ino:0}]));
    // This fixture supplies the resolver-facing subset of a discovered pack.
    const skin = /** @type {import('../../../src/types.d.ts').SkinPack} */ (/** @type {unknown} */ ({id:'pack',actions:{[action.id]:override},files}));
    record(`skin/${kind}`,action,base,skin);
  }
  const output = JSON.stringify({pluginVersion:version,cases},null,2) + '\n';
  const dest = process.argv.includes('--output') ? process.argv[process.argv.indexOf('--output')+1] : join(here,'resolve-vectors.json');
  if (process.argv.includes('--check')) { if (readFileSync(dest,'utf8') !== output) throw new Error('resolve vectors differ'); console.log(`resolve vectors OK: ${cases.length}`); }
  else { writeFileSync(dest,output); console.log(`wrote ${cases.length} resolve vectors`); }
} finally { rmSync(root,{recursive:true,force:true}); }
