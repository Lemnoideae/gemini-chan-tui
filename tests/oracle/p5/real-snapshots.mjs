// Real bridge snapshots with volatile pose, frame, bubble and quota timing omitted.
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {PassThrough} from 'node:stream';
import {execFileSync} from 'node:child_process';
import {getPaths} from '../../../src/paths.mjs';
import {createOverlayBridge} from '../../../src/overlay-bridge.mjs';

/** Build menu snapshots from the live JS bridge, with deterministic clock and isolated state. */
export async function realCases() {
  const originalNow = Date.now;
  const originalZone = process.env.TZ;
  process.env.TZ = 'UTC';
  Date.now = () => 1780315200000;
  /** @type {{commands: object[], snapshotSubset: object, saved: unknown}[]} */
  const cases = [];
  try {
    for (const language of ['ko','en','ja','zh','zh-TW']) {
      const dir = mkdtempSync(join(tmpdir(), 'gc-p5-'));
      const input = new PassThrough(), output = new PassThrough();
      const base = getPaths();
      const paths = {...base, runtimeDir:dir, skinPacksDir:join(dir,'packs/skins'),hookStatePath:join(dir,'state.json'),hookHintPath:join(dir,'tui-hook-hint.json'),telemetryPath:join(dir,'cli-telemetry.json'),tuiConfigPath:join(dir,'tui-config.json'),overlayConfigPath:join(dir,'overlay-config.json'),overlayPidPath:join(dir,'overlay.pid'),customQuotesPath:join(dir,'custom-quotes.json'),quotaSnapshotPath:join(dir,'quota-snapshot.json'),frameCacheDir:join(dir,'frames')};
      writeFileSync(paths.overlayConfigPath, JSON.stringify({showCtx:false, showQuota:true, futureSetting:'preserved'}));
      /** @type {any} */ let last = null;
      let pending = '';
      output.on('data', chunk => { pending += chunk.toString(); let end; while ((end = pending.indexOf('\n')) >= 0) { last = JSON.parse(pending.slice(0,end)); pending = pending.slice(end+1); } });
      try {
        const bridge = await createOverlayBridge({input,output,paths,engineOptions:{enableQuotaPolling:false,presenceDetector:()=>false,language:'en',skin:'default'},overlayOverrides:{size:160,alwaysShow:true,ctxPos:{marginX:77,marginY:88}}});
        bridge.start();
        /** @type {object[]} */ const commands = [];
        const script = [
          {type:'set_language',language}, {type:'select_pose',poseId:'idle'},
          {type:'set_skin',skinId:'pajamas'}, {type:'set_skin',skinId:'../bad'},
          {type:'set_toy',kind:'feather'}, {type:'set_toy',kind:'yarn'}, {type:'set_toy',kind:null},
          {type:'set_quota_pool',poolId:'gemini:5h'}, {type:'set_visibility',mode:'hide'}, {type:'set_visibility',mode:'show'},
          {type:'set_config',patch:{ctxRingDisplay:'click',quotaRingDisplay:'hidden',shadow:'strong',anchor:'top-left',layer:'overlay',ctxReadout:'tokens'}},
          {type:'set_config',patch:{showCtx:true}}, {type:'set_config',patch:{ctxRingDisplay:'always',quotaRingDisplay:'click'}},
          {type:'set_config',patch:{showQuota:false,marginX:-40.4,marginY:99999,ctxPos:{marginX:-1.4,marginY:12.6},quotaPos:{marginX:3.2,marginY:4.8},size:80}},
          {type:'set_config',patch:{showQuota:true,ctxPos:{marginX:'bad',marginY:5},layer:'bad'}},
          {type:'set_always_show',enabled:false}, {type:'set_always_show',enabled:true}, {type:'reset_positions'},
          {type:'set_skin',skinId:'default'}, {type:'set_skin',skinId:'auto'}, {type:'action',name:'auto'}
        ];
        for (const command of script) {
          commands.push(command); bridge.handleCommand(command);
          if (!last) throw new Error('missing bridge snapshot');
          // Menus depend only on these fields; omit dynamic pose, bubble, frame and quota reset timing.
          const subset = {labels:last.labels, actions:last.actions, availableSkins:last.availableSkins, config:last.config, overlayConfig:last.overlayConfig, characterVisible:last.characterVisible, toy:{kind:last.toy?.kind ?? null}, quota:{selection:last.quota?.selection ?? null, pools:(last.quota?.pools ?? []).map((/** @type {any} */ p)=>({id:p.id,label:p.label}))}, logoPath:'$PLUGIN/assets/logo.png'};
          cases.push({commands:[...commands], snapshotSubset:subset, saved:JSON.parse(readFileSync(paths.overlayConfigPath,'utf8'))});
        }
        bridge.stop();
      } finally { input.destroy(); output.destroy(); rmSync(dir,{recursive:true,force:true}); }
    }
  } finally { Date.now = originalNow; if (originalZone === undefined) delete process.env.TZ; else process.env.TZ = originalZone; }
  const py = join(import.meta.dirname, 'reference.py');
  const result = JSON.parse(execFileSync('python3',['-B',py,'--menus'],{encoding:'utf8',input:JSON.stringify(cases.map(c=>c.snapshotSubset)),maxBuffer:16*1024*1024}));
  return cases.map((entry,i)=>({...entry,...result[i]}));
}
